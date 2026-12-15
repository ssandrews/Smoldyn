/* Coupled backward Euler filament dynamics. LGPL, as the surrounding sources.
   Newton uses the complete existing force function, not a local-filament
   approximation. GMRES uses residual differences (default) or an optional cached
   force derivative operator. Nonlinear acceptance always uses the original forces.
   Branch-point constraints are eliminated through the existing node unions. */
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <float.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include "smoldyn.h"
#include "smoldynfuncs.h"
#include "smolfilamentsteric.h"
#include "smolprofile.h"
#include "Geometry.h"
#include "Sphere.h"
#ifdef _OPENMP
#include <omp.h>
#endif

filamentworkptr filWorkAlloc(filamentptr fil,int maxseg);
void filPrepareThermalForces(filamentptr fil);
void filNodes2Angles(filamentptr fil,int lo,int hi);
void filComputeForces(filamentptr fil,int lo,int hi);
filjunctionptr filAddJunction(filamentptr fil,char end,filamentptr target,int node,int bend);
void filRemoveJunction(filjunctionptr junct);

#define FIL_GMRES_RESTART 20
#define FIL_LINE_SEARCH_TRIALS 12
#define FIL_LINE_SEARCH_RECOVERY_TRIALS 21
#define FIL_FAILURE_HOTSPOTS 8
#define FIL_FAILURE_HISTORY 32
#define FIL_DETACH_LIMIT 16

/* Removed junction objects remain owned by the author's reusable junction list.
   Keep identities/order so a failed outer transaction can put them back exactly. */
typedef struct filimplicitdetachment {
 struct filjunctionstruct joint;
 int listindex,targetindex;
 double fraction,residual,h;
 unsigned long long serial;
} FilImplicitDetachment;

/* A bounded trace of the current attempt; retained only when requested. */
typedef struct filfailuretrial {
 double alpha,merit,maxresidual;
 int valid;
} FilFailureTrial;
typedef struct filfailuretrace {
 int basevalid,ntrial,iteration,restarted,usedcached,linearvalid,linearits;
 double gmresinitial,gmrestarget,gmresestimate;
 FilFailureTrial trial[FIL_LINE_SEARCH_RECOVERY_TRIALS];
 struct {
  double merit,estimate,target,maxcorrection;
  int cached,iteration,valid;
 } stalled[8];
 int nstalled;
} FilFailureTrace;
typedef struct filfailureattempt {
 double time,h,residual;
 unsigned long long newton,krylov;
 const char *failure;
 int depth;
} FilFailureAttempt;
/* Avoid team overhead for small networks. Dot products retain serial summation
   order; pointwise corrections/maxima can be distributed without roundoff drift. */
#ifdef _OPENMP
#define FIL_VECTOR_LOOP(body) do { \
 if(p->workers>1 && p->n>=65536) { \
  _Pragma("omp parallel for num_threads(p->workers) schedule(static)") \
  for(i=0;i<p->n;i++) {body;} \
 } else for(i=0;i<p->n;i++) {body;} \
} while(0)
#else
#define FIL_VECTOR_LOOP(body) do {for(i=0;i<p->n;i++) {body;}} while(0)
#endif
struct filamentimplicitstruct {
 int capacity,n,workers,banded,bandedactive,projectlength,jacobiantrial,lengthtangent;
 struct filamentprecondstruct *preconditioner;
 struct filamentconstraintstruct *length;
 struct filamentoperatorstruct *forceoperator;
 struct filamentoperatorstruct *probeoperator;
 int recovery,probevalid,attemptsaved,maxdepth,useddepth;
 const char *failure;
 double innereta,probesize,lasth;
 double *bridge;size_t bridgecapacity;
 struct filimplicitclampstate *clamps;size_t clampcapacity;
 unsigned long long innerretries,newtonrestarts,probereductions,rejected,bisections;
 int cached,cacheactive,cachedblocked;
 double *storage,*x,*r,*trial,*rt,*dx,*diag,*v,*jv,*b,*scratch;
 double hess[21][20],cs[20],sn[20],g[21],y[20];
 double tolerance,lastresidual,maxcontact,maxstretch;
 double epsilon;
 double projecteddefect,maxprojecteddefect,lengthscale;
 unsigned long long steps,newton,krylov,failures;
 unsigned long long residuals,precondbuilds,precondapplies,precondfallbacks;
 unsigned long long projectedsteps,projectedfallbacks;
 unsigned long long operatorfallbacks;
 unsigned long long extendedsearches,extendedaccepts;
 double detachfraction;
 int detachlimit,detachused,ndetached;
 unsigned long long detachserial,detachments,detachrollbacks;
 FilImplicitDetachment detached[FIL_DETACH_LIMIT];
 FilFailureTrace trace;
 FilFailureAttempt history[FIL_FAILURE_HISTORY];
 unsigned historynext,historycount;
};
typedef struct filimplicitclampstate {
 panelforceclampptr clamp;
 struct panelforceclampstruct state;
} FilImplicitClampState;

int filImplicitEnabled(const simptr sim) {
 int ft;
 if(!sim || !sim->filss) return 0;
 for(ft=0;ft<sim->filss->ntype;ft++)
  if(sim->filss->filtypes[ft]->dynamics==FDimplicitnetwork) return 1;
 return 0;
}

void filImplicitFree(struct filamentstericstruct *w) {
 if(!w || !w->implicit) return;
 filPrecondFree(w->implicit->preconditioner);
 filLengthFree(w->implicit->length);
 filOperatorFree(w->implicit->forceoperator);
 filOperatorFree(w->implicit->probeoperator);free(w->implicit->bridge);free(w->implicit->clamps);
 free(w->implicit->storage);free(w->implicit);w->implicit=NULL;
}

static double filImplicitDot(const double *a,const double *b,int n) {
 double sum=0;int i;for(i=0;i<n;i++) sum+=a[i]*b[i];return sum;
}
static double filImplicitMax(const double *a,int n) {
 double value=0;int i;for(i=0;i<n;i++) {
  if(!isfinite(a[i])) return DBL_MAX;
  value=fmax(value,fabs(a[i]));
 }
 return value;
}

static int filImplicitAlloc(struct filamentstericstruct *w,int n) {
 struct filamentimplicitstruct *p;double *s;
 if(!w->implicit) w->implicit=(struct filamentimplicitstruct*)calloc(1,sizeof(*p));
 if(!(p=w->implicit)) return 1;
 if(n>p->capacity) {
  s=(double*)realloc(p->storage,(size_t)n*(FIL_GMRES_RESTART+10)*sizeof(double));
  if(!s) return 1;
  p->storage=s;p->capacity=n;
 }
 p->n=n;s=p->storage;
 p->x=s;s+=n;p->r=s;s+=n;p->trial=s;s+=n;p->rt=s;s+=n;
 p->dx=s;s+=n;p->diag=s;s+=n;p->jv=s;s+=n;p->b=s;s+=n;
 p->scratch=s;s+=n;p->v=s;
 return 0;
}

/* Displacements, rather than absolute coordinates, keep finite differences
   accurate even when the network is far from the coordinate origin. Angles are
   multiplied by standard_length so all residual components have length units.
   A redundant/fixed node has residual x=0; only root coordinates enter forces. */
static int filImplicitAngles(simptr sim,int f) {
 filamentptr fil=sim->filss->steric->filaments[f].fil;int j,d;
 if(!fil->nseg || fil->filtype->dynamics==FDnone) return 0;
 filNodes2Angles(fil,-1,-1);
 for(j=0;j<fil->nseg;j++) for(d=0;d<3;d++) if(!isfinite(fil->segments[j]->ypr[d])) return 1;
 return 0;
}

static int filImplicitInstallFil(simptr sim,int f,const double *x) {
 struct filamentstericstruct *w=sim->filss->steric;
 FilStericFilament *record=&w->filaments[f];filamentptr fil=record->fil;
 int j,d,root,offset=record->nodeoffset,dim=sim->dim;double axis[3];
 if(offset<0 || fil->filtype->dynamics==FDnone) return 0;
 for(j=0;j<=fil->nseg;j++) {
  root=w->nodes[offset+j].parent;
  for(d=0;d<dim;d++) {
   FilStericNode *base=&w->nodes[root];
   double old=base->fil->filtype->dynamics==FDnone?base->fil->nodes[base->node][d]:base->fil->filwork->wnodes[1][base->node][d];
    if(w->implicit->jacobiantrial) {
     old=base->fil->filtype->dynamics==FDnone?base->fil->nodes[base->node][d]:base->fil->filwork->flatnodes[0][dim*base->node+d];
     fil->nodes[j][d]=old+w->implicit->epsilon*w->implicit->scratch[dim*root+d];
    } else fil->nodes[j][d]=old+x[dim*root+d];
  }
 }
 if(dim==3) {
  for(d=0;d<3;d++) axis[d]=fil->filwork->wnodes[1][1][d]-fil->filwork->wnodes[1][0][d];
  Sph_RotateVectorAxisAngle(fil->filwork->wseg0up[1],axis,x[dim*w->nnode+offset]/fil->filtype->stdlen,fil->seg0up);
  for(j=1;j<fil->nseg;j++) fil->segments[j]->ypr[2]=fil->filwork->wroll[1][j]+x[dim*w->nnode+offset+j]/fil->filtype->stdlen;
 }
 for(j=0;j<fil->nseg;j++) {
  double len=0;
  for(d=0;d<dim;d++) {double delta=fil->nodes[j+1][d]-fil->nodes[j][d];len+=delta*delta;}
  if(!isfinite(len) || len<1e-12*fil->filtype->stdlen*fil->filtype->stdlen) return 1;
 }
 return w->implicit->projectlength?0:filImplicitAngles(sim,f);
}

/* Each node owns its residual entries and gathers its physical root force.
   This can share a worker team with geometry/ordinary forces when contacts are off. */
static void filImplicitNodeResidual(simptr sim,const double *x,double *r,int i) {
 struct filamentstericstruct *w=sim->filss->steric;
 FilStericNode *node=&w->nodes[i];filamentptr fil=node->fil;filamenttypeptr t=fil->filtype;
 int d,dim=sim->dim;
 filStericNodeForce(sim,i,1);
 for(d=0;d<dim;d++) {
  r[dim*i+d]=x[dim*i+d];
  if(node->parent==i && !node->fixed) r[dim*i+d]-=sim->dt*node->force[d]/node->drag;
 }
 if(dim==3) {
  r[dim*w->nnode+i]=x[dim*w->nnode+i];
  if(node->node<fil->nseg && t->dynamics!=FDnone) {
   double mu=t->mobility*filSegRollMobility(fil,node->node);
   r[dim*w->nnode+i]-=sim->dt*t->stdlen*mu*fil->filwork->torques[node->node];
  }
 }
}

/* Retain the original contiguous scatter for one worker; a gather is useful
   for ownership across workers, but adds pointer chasing to a serial pass. */
static void filImplicitSerialResidual(simptr sim,const double *x,double *r) {
 struct filamentstericstruct *w=sim->filss->steric;
 struct filamentimplicitstruct *p=w->implicit;
 int i,d,root,dim=sim->dim;
 memcpy(r,x,(size_t)p->n*sizeof(double));
 for(i=0;i<w->nnode;i++) for(d=0;d<dim;d++) w->nodes[i].force[d]=0;
 for(i=0;i<w->nnode;i++) {
  FilStericNode *node=&w->nodes[i];filamentptr fil=node->fil;root=node->parent;
  if(fil->filtype->dynamics!=FDnone)
   for(d=0;d<dim;d++) w->nodes[root].force[d]+=fil->filwork->forces[node->node][d];
 }
 for(i=0;i<w->nnode;i++) {
  FilStericNode *node=&w->nodes[i];filamentptr fil=node->fil;filamenttypeptr t=fil->filtype;
  if(node->parent==i && !node->fixed)
   for(d=0;d<dim;d++) r[dim*i+d]-=sim->dt*node->force[d]/node->drag;
  if(dim==3 && node->node<fil->nseg && t->dynamics!=FDnone) {
   /* Preserve the author's rotational mobility convention: node 0 for the
      first material frame, node 1 for subsequent relative roll coordinates. */
   double mu=t->mobility*filSegRollMobility(fil,node->node);
   r[dim*w->nnode+i]-=sim->dt*t->stdlen*mu*fil->filwork->torques[node->node];
  }
 }
}

/* Keep the same team across dependent worksharing loops. The barriers between
   loops are required: junction forces read other filaments' installed geometry,
   and shared-node gathers read their completed force arrays. */
static int filImplicitTrial(simptr sim,const double *x,double *r,int steric) {
 struct filamentstericstruct *w=sim->filss->steric;
 struct filamentimplicitstruct *p=w->implicit;
 int f,er=0,hasclamp=sim->srfss && sim->srfss->nforceclamp;
 int azimuth=p->projectlength && !p->jacobiantrial && filLengthAzimuthEnabled(p->length);
#ifdef _OPENMP
 int i,slot;
#endif
 if(p->workers>1) {
  filWorkSchedule(sim,p->workers);
#ifdef _OPENMP
#pragma omp parallel num_threads(p->workers) shared(er)
  {
#pragma omp for schedule(static,1) reduction(|:er)
   for(slot=0;slot<p->workers;slot++) for(int next=w->workfirst[slot];next>=0;next=w->filaments[next].worknext)
    er|=filImplicitInstallFil(sim,next,x);
   if(p->projectlength) {
#pragma omp single
     {if(!er && !p->jacobiantrial) {SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthProject(sim,p->length));}}
     int valid=!er;
#pragma omp for schedule(static,1) reduction(|:er)
     for(slot=0;slot<p->workers;slot++) for(int next=w->workfirst[slot];next>=0;next=w->filaments[next].worknext)
      if(valid) er|=filImplicitAngles(sim,next);
     if(azimuth) {
#pragma omp single
      {if(!er) {SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthProjectAzimuth(sim,p->length));}}
     }
   }
#pragma omp single
   {if(!er && filContactOn(sim->filss)) er=filContactForces(sim);}
   if(hasclamp) {
#pragma omp single
    {if(!er) er=surfforceclampsolve(sim);}
   }
#pragma omp for schedule(static,1)
   for(slot=0;slot<p->workers;slot++) for(int next=w->workfirst[slot];next>=0;next=w->filaments[next].worknext) {
    filamentptr fil=w->filaments[next].fil;
    if(!er && fil->nseg && fil->filtype->dynamics!=FDnone) filComputeForces(fil,-1,-1);
   }
   if(!steric) {
#pragma omp for schedule(static)
    for(i=0;i<w->nnode;i++) if(!er) filImplicitNodeResidual(sim,x,r,i);
   }
  }
#endif
 } else {
  for(f=0;f<w->nfilament;f++) er|=filImplicitInstallFil(sim,f,x);
  if(!er && p->projectlength) {
   if(!p->jacobiantrial) {SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthProject(sim,p->length));}
   for(f=0;f<w->nfilament && !er;f++) er=filImplicitAngles(sim,f);
   if(!er && azimuth) {SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthProjectAzimuth(sim,p->length));}
  }
  if(!er && filContactOn(sim->filss)) er=filContactForces(sim);
  if(!er && hasclamp) er=surfforceclampsolve(sim);
  if(!er) filStericOrdinaryForces(sim,1,0);
  if(!er && !steric) filImplicitSerialResidual(sim,x,r);
 }
 return er;
}

static int filImplicitResidual(simptr sim,const double *x,double *r) {
 struct filamentstericstruct *w=sim->filss->steric;
 struct filamentimplicitstruct *p=w->implicit;
 int i,er=0,steric=filStericEnabled(sim);
 p->residuals++;
 SMOL_PROFILE_RUN(SP_IMPLICIT_TRIAL,er=filImplicitTrial(sim,x,r,steric));
 if(er) return 1;
 if(steric) {
  SMOL_PROFILE_RUN(SP_STERIC,er=filStericForces(sim));if(er) return 1;
  if(p->workers>1) {
#ifdef _OPENMP
#pragma omp parallel for num_threads(p->workers) schedule(static)
#endif
   for(i=0;i<w->nnode;i++) filImplicitNodeResidual(sim,x,r,i);
  } else filImplicitSerialResidual(sim,x,r);
 }
 return filImplicitMax(r,p->n)==DBL_MAX;
}

static int filImplicitLengthPrecondition(simptr sim,const double *in,double *out) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;int er;
 SMOL_PROFILE_RUN(SP_PRECOND_APPLY,er=filLengthPrecondition(sim,p->length,p->bandedactive?p->preconditioner:NULL,in,out));
 if(p->bandedactive) p->precondapplies++;
 return er;
}

static int filImplicitProduct(simptr sim,const double *v,double *out) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 double vmax=filImplicitMax(v,p->n),epsilon;int i,er;
 if(vmax==0) {memset(out,0,(size_t)p->n*sizeof(double));return 0;}
 if(p->cacheactive) {
  const double *motion=v;
  if(p->lengthtangent) {
   SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthTangent(sim,p->length,v,p->scratch));if(er) return 1;
   motion=p->scratch;
  }
  SMOL_PROFILE_RUN(SP_OPERATOR_APPLY,er=filOperatorApply(sim,p->forceoperator,motion,out));if(er) return 1;
  FIL_VECTOR_LOOP(out[i]=v[i]-out[i]);
  if(p->lengthtangent) {
   if(filImplicitLengthPrecondition(sim,out,p->scratch)) return 1;
   memcpy(out,p->scratch,(size_t)p->n*sizeof(double));
  } else if(p->bandedactive) {
   SMOL_PROFILE_RUN(SP_PRECOND_APPLY,filPrecondApply(sim,p->preconditioner,out,p->scratch));p->precondapplies++;
   memcpy(out,p->scratch,(size_t)p->n*sizeof(double));
  } else FIL_VECTOR_LOOP(out[i]/=p->diag[i]);
  return 0;
 }
 /* Keep normal probes unchanged unless contact/wall geometry requires a
    smaller local displacement. Tangent motion, not the unconstrained proposal,
    determines how far the actual contact features move. */
 epsilon=p->probesize/vmax;
 if(p->lengthtangent) {
  SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthTangent(sim,p->length,v,p->scratch));if(er) return 1;
 }
 if(p->recovery && p->probevalid) {
  double local=filOperatorProbeLimit(sim,p->probeoperator,p->lengthtangent?p->scratch:v,epsilon);
  if(local<epsilon) {epsilon=local;p->probereductions++;}
 }
 FIL_VECTOR_LOOP(p->trial[i]=p->x[i]+epsilon*v[i]);
 if(p->lengthtangent) {p->jacobiantrial=1;p->epsilon=epsilon;}
 er=filImplicitResidual(sim,p->trial,p->rt);p->jacobiantrial=0;
 if(er) return 1;
 if(p->lengthtangent) {
  FIL_VECTOR_LOOP(out[i]=(p->rt[i]-p->r[i])/epsilon);
  if(filImplicitLengthPrecondition(sim,out,p->scratch)) return 1;
  memcpy(out,p->scratch,(size_t)p->n*sizeof(double));
 } else if(p->bandedactive) {
  FIL_VECTOR_LOOP(out[i]=(p->rt[i]-p->r[i])/epsilon);
  SMOL_PROFILE_RUN(SP_PRECOND_APPLY,filPrecondApply(sim,p->preconditioner,out,p->scratch));p->precondapplies++;
  memcpy(out,p->scratch,(size_t)p->n*sizeof(double));
 } else FIL_VECTOR_LOOP(out[i]=(p->rt[i]-p->r[i])/(epsilon*p->diag[i]));
 return 0;
}

/* A failure-only force breakdown. Use a private scratch force/torque buffer
   for each filament; the native force laws and RNG cache stay intact. */
void filAddStretchForces(filamentptr fil,int lo,int hi);
void filAddBendForces(filamentptr fil,int lo,int hi);
void filAddJunctionForces(filamentptr fil,int lo,int hi);
void filAddSurfForces(filamentptr fil,int lo,int hi);
void filAddConfineForces(filamentptr fil,int lo,int hi);
void filAddContactForces(filamentptr fil,int lo,int hi);

static void filFailureVec(FILE *out,const double *v,int n) {
 for(int i=0;i<n;i++) fprintf(out," %.17g",v[i]);
}

static int filFailureNear(const struct filamentstericstruct *w,const filamentptr fil,int node,
                         const int *hot,int nhot) {
 int off=fil->stericnodeoffset;
 if(off<0) return 0;
 for(int k=0;k<nhot;k++) if(w->nodes[off+node].parent==hot[k] ||
     (w->nodes[hot[k]].fil==fil && abs(w->nodes[hot[k]].node-node)<=2)) return 1;
 return 0;
}

static void filFailureGeometry(FILE *out,simptr sim,const char *state,const int *hot,int nhot) {
 struct filamentstericstruct *w=sim->filss->steric;
 int dim=sim->dim;
 fprintf(out,"STATE %s pairs %d contacts %llu\n",state,w->npair,w->contacts);
 if(sim->srfss) for(int s=0;s<sim->srfss->nsrf;s++) {
  surfaceptr surf=sim->srfss->srflist[s];
  for(int j=0;j<surf->npanel[PSrect];j++) {
   panelptr panel=surf->panels[PSrect][j];
   panelforceclampptr c=panel->forceclamp;
   if(c) fprintf(out,"CLAMP %s %s %.17g %.17g %.17g %d\n",surf->sname,panel->pname,
                 c->trialposition,c->force,c->reaction,c->lastiterations);
  }
 }
 for(int i=0;i<w->nnode;i++) {
  FilStericNode *node=&w->nodes[i];filamentptr fil=node->fil;
  int j=node->node;filamentworkptr fw=fil->filwork;
  fprintf(out,"NODE %d %s %s %d %d %d %.17g",i,fil->filtype->ftname,fil->filname,j,node->parent,node->fixed,node->drag);
  filFailureVec(out,fil->nodes[j],dim);
  if(fw && fil->filtype->dynamics!=FDnone) {
   filFailureVec(out,fw->forces[j],dim);filFailureVec(out,fw->thermforce[j],dim);
  }
  fputc('\n',out);
  if(j<fil->nseg) {
   segmentptr seg=fil->segments[j];
   fprintf(out,"SEGMENT %d %.17g %.17g",i,seg->len,seg->thk);
   filFailureVec(out,seg->ypr,dim==3?3:1);if(dim==3) filFailureVec(out,seg->qabs,4);
   if(dim==3 && fw && fil->filtype->dynamics!=FDnone)
    fprintf(out," %.17g %.17g",fw->torques[j],fw->thermtorque[j]);
   fputc('\n',out);
  }
 }
 for(int i=0;i<sim->filss->njunct;i++) {
  filjunctionptr joint=sim->filss->junctlist[i];filamentptr a=joint->fil,b=joint->target;
  double tm[3],td[3],lm,ld,c,s,phi,kappa,theta,kaz,kj;
  int ma,mb;
  if(!a->nseg || !b->nseg || joint->node<0 || joint->node>b->nseg) continue;
  int good=filJunctionGeometry(joint,dim,tm,td,&lm,&ld,&c,&s,&ma,&mb);
  int azim=dim==3 && filBranchDazim(joint,&phi);
  filJunctionParams(joint,dim,&kappa,&theta,&kaz,&kj);
  fprintf(out,"JUNCTION %s %s %c %s %s %d %d %d %.17g %.17g %.17g %.17g %.17g %d\n",
          a->filtype->ftname,a->filname,joint->end,b->filtype->ftname,b->filname,joint->node,
          joint->rigid,joint->bend,good?acos(c):NAN,joint->azim0,azim?phi:NAN,kappa,kaz,
          a->filtype->branchazimuthspring);
 }
 /* Recompute exactly the same trimmed contact geometry. The optional
    parallel contact array is absent on the serial path and can be stale. */
 if(filStericEnabled(sim)) for(int k=0;k<w->npair;k++) {
  FilStericSegment *a=&w->segments[w->pairs[k].a],*b=&w->segments[w->pairs[k].b];
  double s,t,normal[3],distance,radius=a->radius+b->radius;
  int near=filFailureNear(w,a->fil,a->index,hot,nhot) || filFailureNear(w,a->fil,a->index+1,hot,nhot) ||
           filFailureNear(w,b->fil,b->index,hot,nhot) || filFailureNear(w,b->fil,b->index+1,hot,nhot);
  distance=filStericGeometry(a->segment,b->segment,&s,&t,normal);
  if(distance>=radius && (!near || distance>radius+w->skin)) continue;
  fprintf(out,"CAPSULE %s %s %d %s %s %d %.17g %.17g %.17g %.17g %.17g",
          a->fil->filtype->ftname,a->fil->filname,a->index,b->fil->filtype->ftname,b->fil->filname,b->index,
          distance,radius,s,t,2/(1/a->stiffness+1/b->stiffness));
  filFailureVec(out,normal,dim);fputc('\n',out);
 }
}

/* Store mobility-weighted force components in residual coordinates. Their
   directional slopes expose which interaction turns a correction uphill. */
static int filFailureComponents(simptr sim,double *parts) {
 struct filamentstericstruct *w=sim->filss->steric;int n=w->implicit->n,dim=sim->dim,maxseg=0;
 void (*force[])(filamentptr,int,int)={filAddStretchForces,filAddBendForces,filAddJunctionForces,
                                     filAddSurfForces,filAddConfineForces,filAddContactForces};
 double (*v)[3],**ptr,*torque;
 for(int f=0;f<w->nfilament;f++) if(w->filaments[f].nseg>maxseg) maxseg=w->filaments[f].nseg;
 v=calloc((size_t)maxseg+1,sizeof(*v));ptr=calloc((size_t)maxseg+1,sizeof(*ptr));
 torque=calloc((size_t)maxseg+1,sizeof(*torque));
 if(!v || !ptr || !torque) {free(v);free(ptr);free(torque);return 1;}
 memset(parts,0,6*(size_t)n*sizeof(double));
 for(int j=0;j<=maxseg;j++) ptr[j]=v[j];
 for(int f=0;f<w->nfilament;f++) {
  FilStericFilament *record=&w->filaments[f];filamentptr fil=record->fil;
  filamentworkptr fw=fil->filwork;int off=record->nodeoffset;
  if(off<0 || !fil->nseg || fil->filtype->dynamics==FDnone || !fw) continue;
  double **savedforce=fw->forces,*savedtorque=fw->torques;
  fw->forces=ptr;fw->torques=torque;
  for(int k=0;k<6;k++) {
   double *part=parts+(size_t)k*n;
   memset(v,0,((size_t)fil->nseg+1)*sizeof(*v));memset(torque,0,(size_t)fil->nseg*sizeof(*torque));
   force[k](fil,-1,-1);
   for(int j=0;j<=fil->nseg;j++) {
    int root=w->nodes[off+j].parent;
    if(!w->nodes[root].fixed) for(int d=0;d<dim;d++)
     part[dim*root+d]-=sim->dt*v[j][d]/w->nodes[root].drag;
    if(dim==3 && j<fil->nseg)
     part[dim*w->nnode+off+j]-=sim->dt*fil->filtype->stdlen*fil->filtype->mobility*filSegRollMobility(fil,j)*torque[j];
   }
  }
  fw->forces=savedforce;fw->torques=savedtorque;
 }
 free(v);free(ptr);free(torque);return 0;
}

static void filFailurePositions(FILE *out,simptr sim) {
 struct filamentstericstruct *w=sim->filss->steric;
 for(int f=0;f<w->nfilament;f++) {
  FilStericFilament *record=&w->filaments[f];filamentptr fil=record->fil;
  filamentworkptr fw=fil->filwork;int off=record->nodeoffset;
  if(off<0 || !fil->nseg) continue;
  fprintf(out,"FILAMENT %s %s %d %d %d %d %.17g %.17g\n",fil->filtype->ftname,fil->filname,
          off,fil->nseg,fil->endstate[0],fil->endstate[1],fil->lenbank[0],fil->lenbank[1]);
  if(!fw || fil->filtype->dynamics==FDnone || !w->implicit->attemptsaved) continue;
  fprintf(out,"UP %d",off);filFailureVec(out,fw->wseg0up[2],3);filFailureVec(out,fw->wseg0up[1],3);fputc('\n',out);
  for(int j=0;j<=fil->nseg;j++) {
   fprintf(out,"START %d",off+j);filFailureVec(out,fw->wnodes[2][j],sim->dim);filFailureVec(out,fw->wnodes[1][j],sim->dim);
   if(j<fil->nseg && sim->dim==3) fprintf(out," %.17g %.17g",fw->wroll[2][j],fw->wroll[1][j]);
   fputc('\n',out);
  }
 }
}

static int filFailureHotspots(FILE *out,simptr sim,int *hot) {
 struct filamentstericstruct *w=sim->filss->steric;struct filamentimplicitstruct *p=w->implicit;
 int count=0,dim=sim->dim;
 double scores[FIL_FAILURE_HOTSPOTS]={0};
 for(int i=0;i<w->nnode;i++) {
  double value=filImplicitDot(p->r+dim*i,p->r+dim*i,dim);
  if(dim==3) value+=p->r[dim*w->nnode+i]*p->r[dim*w->nnode+i];
  if(value<=0) continue;
  int k=count;
  if(k==FIL_FAILURE_HOTSPOTS) k--;
  if(count==FIL_FAILURE_HOTSPOTS && value<=scores[k]) continue;
  while(k>0 && value>scores[k-1]) {scores[k]=scores[k-1];hot[k]=hot[k-1];k--;}
  scores[k]=value;hot[k]=i;
  if(count<FIL_FAILURE_HOTSPOTS) count++;
 }
 for(int k=0;k<count;k++) {
  FilStericNode *v=&w->nodes[hot[k]];
  fprintf(out,"HOT %d %s %s %d %.17g\n",hot[k],v->fil->filtype->ftname,v->fil->filname,v->node,scores[k]);
 }
 return count;
}

/* Extra force evaluations are allowed only on the terminal rejection. The
   caller immediately rolls back coordinates and clamp state. No chemistry,
   random draws, or changes to a trajectory that could still be accepted. */
static void filFailureProbe(FILE *out,simptr sim) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 int n=p->n,partsvalid=0;
 double magnitude=filImplicitMax(p->dx,n),norm=filImplicitDot(p->r,p->r,n);
 double *work,*x,*r,*baseparts=NULL,*parts=NULL;
 if(!(magnitude>0 && magnitude<DBL_MAX && norm>0)) return;
 work=calloc(2*(size_t)n,sizeof(double));if(!work) return;
 x=work;r=x+n;
 if(!p->projectlength && (baseparts=calloc(12*(size_t)n,sizeof(double)))) {
  parts=baseparts+6*(size_t)n;partsvalid=!filFailureComponents(sim,baseparts);
 }
 if(!p->projectlength && !filImplicitProduct(sim,p->dx,r)) {
  double error=0;
  if(p->bandedactive) filPrecondApply(sim,p->preconditioner,p->r,x);
  else for(int i=0;i<n;i++) x[i]=p->r[i]/p->diag[i];
  for(int i=0;i<n;i++) {double e=x[i]+r[i];error+=e*e;}
  fprintf(out,"GMRES_DIRECTION_RECHECK %.17g target %.17g estimate %.17g\n",
          sqrt(error),p->trace.gmrestarget,p->trace.gmresestimate);
 }
 for(int k=0;k<3;k++) {
  double scale=p->lengthscale*(k==0?1e-4:k==1?1e-5:1e-6);
  double alpha=fmin(0.25,scale/magnitude),slope=0,defect=0;
  for(int i=0;i<n;i++) x[i]=p->x[i]+alpha*p->dx[i];
  if(filImplicitResidual(sim,x,r)) {fprintf(out,"PROBE %.17g invalid\n",alpha);continue;}
  for(int i=0;i<n;i++) {
   double dr=(r[i]-p->r[i])/alpha,e=dr+p->r[i];
   slope+=p->r[i]*dr;defect+=e*e;
  }
  fprintf(out,"PROBE %.17g merit %.17g slope %.17g ideal %.17g relative_linear_defect %.17g\n",
          alpha,0.5*filImplicitDot(r,r,n),slope,-norm,sqrt(defect/norm));
  if(partsvalid && !filFailureComponents(sim,parts)) {
   double subtotal=filImplicitDot(p->r,p->dx,n);
   static const char *names[]={"stretch","bend_twist","junction","surface","confinement","native_contact"};
   fprintf(out,"SLOPE displacement %.17g\n",subtotal);
   for(int j=0;j<6;j++) {
    double value=0;
    for(int i=0;i<n;i++) value+=p->r[i]*(parts[(size_t)j*n+i]-baseparts[(size_t)j*n+i])/alpha;
    fprintf(out,"SLOPE %s %.17g\n",names[j],value);subtotal+=value;
   }
   /* Thermal force is frozen. The balance includes capsule sterics and
      roundoff; label it as a remainder rather than a separate oracle. */
   fprintf(out,"SLOPE remainder_capsules %.17g\n",slope-subtotal);
  }
 }
 free(baseparts);free(work);
}

static void filFailureDump(simptr sim,int depth) {
 struct filamentstericstruct *w=sim->filss->steric;
 struct filamentimplicitstruct *p=w->implicit;
 FilFailureTrace *t=&p->trace;
 char path[STRCHARLONG+STRCHAR];int hot[FIL_FAILURE_HOTSPOTS],nhot=0;
 unsigned long long evaluations=w->evaluations,rebuilds=w->rebuilds,residuals=p->residuals;
 int len=snprintf(path,sizeof(path),"%s%s",sim->filepath,sim->filss->failurefile);
 FILE *out=len<0 || (size_t)len>=sizeof(path)?NULL:fopen(path,"a");
 if(!out) {simLog(sim,5,"WARNING: cannot write filament diagnostic %s\n",sim->filss->failurefile);return;}
 fprintf(out,"SMOLDYN_FILAMENT_FAILURE 1\nMODEL %s\nVERSION %s\n",sim->filename,VERSION);
 fprintf(out,"FAILURE %.17g h %.17g depth %d tolerance %.17g max_residual %.17g dim %d variables %d reason %s\n",
         sim->time,sim->dt,depth,p->tolerance,p->lastresidual,sim->dim,p->n,p->failure?p->failure:"mechanical setup");
 fprintf(out,"SOLVER constrained %d preconditioner %d inner_eta %.17g probe_size %.17g\n",
         p->projectlength,p->banded,p->innereta,p->probesize);
 for(int f=0;f<sim->filss->ntype;f++) {
  filamenttypeptr type=sim->filss->filtypes[f];
  fprintf(out,"AZIMUTH_SOFTEN_ANGLE %s %.17g\n",type->ftname,asin(sqrt(type->branchazimuthsoften)));
 }
 for(unsigned k=0;k<p->historycount;k++) {
  FilFailureAttempt *a=&p->history[(p->historynext+FIL_FAILURE_HISTORY-p->historycount+k)%FIL_FAILURE_HISTORY];
  fprintf(out,"ATTEMPT %.17g %.17g %d %.17g %llu %llu %s\n",a->time,a->h,a->depth,a->residual,a->newton,a->krylov,
          a->failure?a->failure:"accepted");
 }
 filFailurePositions(out,sim);
 if(t->basevalid) {
  fprintf(out,"BASE_MERIT %.17g\n",0.5*filImplicitDot(p->r,p->r,p->n));
  if(t->linearvalid) fprintf(out,"GMRES %s iteration %d restart %d products %d initial %.17g target %.17g estimate %.17g\n",
                             t->usedcached?"cached":"finite_difference",t->iteration,t->restarted,t->linearits,
                             t->gmresinitial,t->gmrestarget,t->gmresestimate);
  for(int k=0;k<t->nstalled;k++) if(t->stalled[k].valid)
   fprintf(out,"STALLED %s %d %.17g %.17g %.17g %.17g\n",t->stalled[k].cached?"cached":"finite_difference",
           t->stalled[k].iteration,t->stalled[k].merit,t->stalled[k].estimate,t->stalled[k].target,t->stalled[k].maxcorrection);
  nhot=filFailureHotspots(out,sim,hot);
  for(int j=0;j<t->ntrial;j++) {
   FilFailureTrial *a=&t->trial[j];
   if(a->valid) fprintf(out,"TRIAL %.17g %.17g %.17g\n",a->alpha,a->merit,a->maxresidual);
   else fprintf(out,"TRIAL %.17g invalid\n",a->alpha);
  }
  for(int i=0;i<p->n;i++)
   fprintf(out,"VECTOR %d %.17g %.17g %.17g\n",i,p->x[i],p->r[i],t->linearvalid?p->dx[i]:0.0);
  if(t->ntrial && t->trial[t->ntrial-1].valid && p->failure && !strcmp(p->failure,"Newton backtracking")) {
   for(int i=0;i<p->n;i++) fprintf(out,"LAST_TRIAL_VECTOR %d %.17g %.17g\n",i,p->trial[i],p->rt[i]);
   filFailureGeometry(out,sim,"last_rejected_trial",hot,nhot);
  }
  if(!filImplicitResidual(sim,p->x,p->scratch)) {
   double mismatch=0;
   for(int i=0;i<p->n;i++) mismatch=fmax(mismatch,fabs(p->scratch[i]-p->r[i]));
   fprintf(out,"BASE_RECHECK_MAX_DIFF %.17g\n",mismatch);
   filFailureGeometry(out,sim,"newton_base",hot,nhot);
   if(mismatch<=1e-8*fmax(p->tolerance,p->lastresidual) && t->ntrial && p->failure && !strcmp(p->failure,"Newton backtracking"))
    filFailureProbe(out,sim);
  } else fprintf(out,"BASE_RECHECK_INVALID\n");
 } else fprintf(out,"NO_VALID_RESIDUAL\n");
 fprintf(out,"DIAGNOSTIC_EVALUATIONS %llu %llu %llu\n",p->residuals-residuals,w->evaluations-evaluations,w->rebuilds-rebuilds);
 p->residuals=residuals;w->evaluations=evaluations;w->rebuilds=rebuilds;
 fprintf(out,"END_SMOLDYN_FILAMENT_FAILURE\n");
 int io=ferror(out);if(fclose(out)) io=1;
 if(io) simLog(sim,5,"WARNING: incomplete filament diagnostic %s\n",path);
 else simLog(sim,5,"Filament failure diagnostic: %s\n",path);
}

/* Left-preconditioned restarted GMRES. Only vectors and a small Hessenberg
   matrix are stored. Modified Gram-Schmidt is reorthogonalized for robustness. */
static int filImplicitLinear(simptr sim,int limit,int projected) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 int i,j,k,pass,total=0,m,n=p->n;double beta,initial,target,dot,c,s,a,b;
 memset(p->dx,0,(size_t)n*sizeof(double));
 if(p->lengthtangent) {
  if(filImplicitLengthPrecondition(sim,p->r,p->b)) {p->failure="constraint-aware preconditioner";return 1;}
  FIL_VECTOR_LOOP(p->b[i]=-p->b[i]);
 } else if(p->bandedactive) {
  SMOL_PROFILE_RUN(SP_PRECOND_APPLY,filPrecondApply(sim,p->preconditioner,p->r,p->b));p->precondapplies++;
  FIL_VECTOR_LOOP(p->b[i]=-p->b[i]);
 } else FIL_VECTOR_LOOP(p->b[i]=-p->r[i]/p->diag[i]);
 /* A fixed relative Krylov error can dominate timestep refinement when there
    is no outer Newton correction. Scale the predictor's target with its RMS
    displacement/segment length, so the linear error tends to O(h^2). Cap at
    1 percent for large steps; final acceptance still uses the full defect.
    Keep the original Newton path bitwise unchanged. */
 initial=sqrt(filImplicitDot(p->b,p->b,n));
 target=fmax(1e-14,(projected?fmin(0.01,initial/(sqrt((double)n)*p->lengthscale)):p->innereta)*initial);
 /* Do not resolve tiny startup motions far below the requested physical
    residual tolerance. Use a conservative diagonal scale for this absolute
    inner floor; acceptance is always checked with the unscaled full defect.
    With tolerance refinement this floor also vanishes. */
 if(projected) target=fmax(target,0.1*p->tolerance/fmax(1,filImplicitMax(p->diag,n)));
 if(sim->filss->failurefile[0]) {
  p->trace.linearvalid=1;p->trace.linearits=0;p->trace.usedcached=p->cacheactive;
  p->trace.gmresinitial=initial;p->trace.gmrestarget=target;p->trace.gmresestimate=initial;
 }
 while(total<limit) {
  if(total) {
   if(filImplicitProduct(sim,p->dx,p->jv)) {p->failure="Jacobian product";return 1;}
   if(p->lengthtangent) {
    if(filImplicitLengthPrecondition(sim,p->r,p->b)) {p->failure="constraint-aware preconditioner";return 1;}
    FIL_VECTOR_LOOP(p->b[i]=-p->b[i]-p->jv[i]);
   } else if(p->bandedactive) {
    SMOL_PROFILE_RUN(SP_PRECOND_APPLY,filPrecondApply(sim,p->preconditioner,p->r,p->b));p->precondapplies++;
    FIL_VECTOR_LOOP(p->b[i]=-p->b[i]-p->jv[i]);
   } else FIL_VECTOR_LOOP(p->b[i]=-p->r[i]/p->diag[i]-p->jv[i]);
  }
  beta=sqrt(filImplicitDot(p->b,p->b,n));
  if(sim->filss->failurefile[0]) p->trace.gmresestimate=beta;
  if(beta<=target) return 0;
  FIL_VECTOR_LOOP(p->v[i]=p->b[i]/beta);
  memset(p->hess,0,sizeof(p->hess));memset(p->g,0,sizeof(p->g));p->g[0]=beta;
  m=0;
  for(j=0;j<FIL_GMRES_RESTART && total<limit;j++,total++) {
   if(filImplicitProduct(sim,p->v+(size_t)j*n,p->jv)) {p->failure="Jacobian product";return 1;}
   p->krylov++;
   for(pass=0;pass<2;pass++) for(k=0;k<=j;k++) {
    dot=filImplicitDot(p->jv,p->v+(size_t)k*n,n);p->hess[k][j]+=dot;
    FIL_VECTOR_LOOP(p->jv[i]-=dot*p->v[(size_t)k*n+i]);
   }
   p->hess[j+1][j]=sqrt(filImplicitDot(p->jv,p->jv,n));
   if(p->hess[j+1][j]>1e-30) {
    FIL_VECTOR_LOOP(p->v[(size_t)(j+1)*n+i]=p->jv[i]/p->hess[j+1][j]);
   }
   for(k=0;k<j;k++) {
    a=p->hess[k][j];b=p->hess[k+1][j];
    p->hess[k][j]=p->cs[k]*a+p->sn[k]*b;p->hess[k+1][j]=-p->sn[k]*a+p->cs[k]*b;
   }
   a=p->hess[j][j];b=p->hess[j+1][j];dot=hypot(a,b);
   if(dot<1e-30) {p->failure="GMRES breakdown";return 1;}
   c=a/dot;s=b/dot;p->cs[j]=c;p->sn[j]=s;
   p->hess[j][j]=dot;p->hess[j+1][j]=0;
   p->g[j+1]=-s*p->g[j];p->g[j]*=c;m=j+1;
   if(fabs(p->g[j+1])<=target) {total++;break;}
  }
  for(k=m-1;k>=0;k--) {
   a=p->g[k];for(j=k+1;j<m;j++) a-=p->hess[k][j]*p->y[j];
   p->y[k]=a/p->hess[k][k];
  }
  if(sim->filss->failurefile[0]) {
   p->trace.linearits=total;p->trace.gmresestimate=fabs(p->g[m]);
  }
  if(p->workers>1 && n>=65536) {
   FIL_VECTOR_LOOP(int col;for(col=0;col<m;col++) p->dx[i]+=p->y[col]*p->v[(size_t)col*n+i]);
  } else for(k=0;k<m;k++) for(i=0;i<n;i++) p->dx[i]+=p->y[k]*p->v[(size_t)k*n+i];
  if(fabs(p->g[m])<=target) return 0;
 }
 p->failure="GMRES iteration limit";return 1;
}

/* Reused by regular linearizations and a checked finite-difference retry.
   The saved flat coordinates must be owned storage, never wnodes[0]. */
static void filImplicitFreezeLength(simptr sim) {
 struct filamentstericstruct *w=sim->filss->steric;struct filamentimplicitstruct *p=w->implicit;int f,j,er;
 p->lengthtangent=0;if(!p->projectlength) return;
 /* A length-only tangent omits the one-sided angular reaction. Near that
    active set, use full nonlinear, length-and-angle-projected probes. */
 if(filLengthAzimuthNear(p->length)) return;
 SMOL_PROFILE_RUN(SP_LENGTH_PROJECT,er=filLengthFreeze(sim,p->length,p->diag));
 if(er) return;
 p->lengthtangent=1;
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
  for(j=0;j<=fil->nseg;j++) memcpy(fil->filwork->flatnodes[0]+sim->dim*j,fil->nodes[j],(size_t)sim->dim*sizeof(double));
 }
}
static int filImplicitOperatorFallback(simptr sim) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 p->cacheactive=0;p->cachedblocked=1;p->operatorfallbacks++;
 if(filImplicitResidual(sim,p->x,p->r)) return 1;
 filImplicitFreezeLength(sim);
 p->probevalid=p->recovery && !filOperatorGeometryBuild(sim,&p->probeoperator);return 0;
}

static int filImplicitTryStep(simptr sim,int workers) {
 struct filamentstericstruct *w=sim->filss->steric;
 struct filamentimplicitstruct *p;
 int f,i,j,d,n,iter,limit=1,krylov=1,er=0,dim=sim->dim,projected=0,acceptedprojected=0,cachedtrial=0,restarted=0,linearerror;
 double norm,next,alpha,projectedtol=DBL_MAX;
 int trace=sim->filss->failurefile[0]!=0 || (w->implicit && w->implicit->detachfraction>0);
 if(w->nnode>INT_MAX/(dim+1)) return 1;
 n=w->nnode*(dim==3?4:2);if(!n) return surfforceclampsolve(sim);
 if(filImplicitAlloc(w,n)) return 1;
 p=w->implicit;p->workers=workers;p->tolerance=DBL_MAX;p->banded=p->bandedactive=0;
 if(trace) memset(&p->trace,0,sizeof(p->trace));
 p->attemptsaved=0;p->failure="initialization";p->lastresidual=DBL_MAX;p->lasth=sim->dt;p->innereta=0.05;p->probesize=1e-9;p->probevalid=0;
 p->lengthscale=DBL_MAX;
 p->cached=p->cacheactive=p->cachedblocked=0;
 p->projectlength=filLengthEnabled(sim);
 p->jacobiantrial=p->lengthtangent=0;
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;filamenttypeptr t=fil->filtype;
  if(!fil->nseg || t->dynamics==FDnone) continue;
  if(!fil->filwork && !filWorkAlloc(fil,fil->maxseg)) return 1;
  if(!(t->stdlen>0)) return 1;
  if(t->dynamics!=FDnone) {
   p->tolerance=fmin(p->tolerance,t->implicittol);limit=limit>t->implicititerations?limit:t->implicititerations;
   krylov=krylov>t->implicitkrylov?krylov:t->implicitkrylov;
   p->banded=t->implicitpreconditioner;
   p->lengthscale=fmin(p->lengthscale,t->stdlen);
   projected=t->implicitmethod;
   p->cached=t->implicitjacobian;
   projectedtol=fmin(projectedtol,t->projectedtol);
  }
  for(j=0;j<=fil->nseg;j++) memcpy(fil->filwork->wnodes[1][j],fil->nodes[j],3*sizeof(double));
  memcpy(fil->filwork->wseg0up[1],fil->seg0up,3*sizeof(double));
  for(j=0;j<fil->nseg;j++) {fil->filwork->wroll[1][j]=fil->segments[j]->ypr[2];fil->filwork->flatnodes[1][j]=fil->roll[j];}
 }
 p->attemptsaved=1;
 if(surfforceclampstep(sim)) {p->failure="force-clamp approach";return 1;}
 if(p->projectlength && filLengthPrepare(sim,&p->length)) {
  p->failure="length constraint setup";return 1;
 }
 memset(p->x,0,(size_t)n*sizeof(double));
 /* Thermal noise is supplied by the outer interval / Brownian-bridge wrapper.
    It is never redrawn by a Newton or line-search recovery. */
 for(i=0;i<n;i++) p->diag[i]=1;
 for(i=0;i<w->nnode;i++) {
  FilStericNode *node=&w->nodes[i];filamenttypeptr t=node->fil->filtype;
  int root=node->parent;double length=t->stdlen,mu,stiff;
  if(node->fixed || w->nodes[root].fixed || t->dynamics==FDnone) continue;
  mu=1/w->nodes[root].drag;
  stiff=2*fmax(t->klen,0)+8*fmax(t->kypr[0],t->kypr[1])/(length*length)+t->confineforce;
  if(t->elongmodel && t->klen<0 && node->node>=node->fil->nseg-1)
   stiff+=fmax(0,filSegmentStiffness(node->fil,node->fil->nseg-1));
  stiff+=4*(t->branchforceangle+t->branchforceazimuth)/(length*length)+4*t->sterick;
  for(d=0;d<dim;d++) p->diag[dim*root+d]+=sim->dt*mu*stiff;
  if(dim==3 && node->node<node->fil->nseg) p->diag[dim*w->nnode+i]+=4*sim->dt*t->mobility*filSegRollMobility(node->fil,node->node)*fmax(0,t->kypr[2]);
  p->maxstretch=fmax(p->maxstretch,sim->dt*t->mobility*(t->elongmodel && t->klen<0?filSegmentStiffness(node->fil,node->fil->nseg-1):t->klen));
 }
 if(filImplicitResidual(sim,p->x,p->r)) {
  /* An infeasible clamp or invalid geometry can fail before r is initialized. */
  p->lastresidual=DBL_MAX;p->failure="initial residual or constraint projection";
  return 1;
 }
 if(trace) p->trace.basevalid=1;
restartnewton:
 for(iter=0;!er && iter<limit;iter++) {
  p->lastresidual=filImplicitMax(p->r,n);
  if(p->lastresidual<=p->tolerance && (!p->projectlength || filLengthSatisfied(p->length))) break;
  p->newton++;
  p->lengthtangent=0;
  /* Freeze factors throughout a GMRES solve; refresh at the next accepted
     Newton geometry. This operation never evaluates or alters physical forces. */
  if(p->banded) {
   p->precondbuilds++;
   SMOL_PROFILE_RUN(SP_PRECOND_BUILD,p->bandedactive=!filPrecondBuild(sim,&p->preconditioner,p->diag));
   if(!p->bandedactive) {
    if(!p->precondfallbacks) simLog(sim,5,"WARNING: banded preconditioner setup failed; using diagonal scaling for this Newton correction\n");
    p->precondfallbacks++;
   }
  }
  filImplicitFreezeLength(sim);
  p->cacheactive=0;
  if(p->cached && !p->cachedblocked) {
   int buildfailed=1;
   if(!p->projectlength || p->lengthtangent) {SMOL_PROFILE_RUN(SP_OPERATOR_BUILD,buildfailed=filOperatorBuild(sim,&p->forceoperator,workers));}
   if(buildfailed) {p->cachedblocked=1;p->operatorfallbacks++;}
   else p->cacheactive=1;
  }
  p->probevalid=0;
  if(p->recovery && !p->cacheactive) p->probevalid=!filOperatorGeometryBuild(sim,&p->probeoperator);
retrylinear:
  if(trace) {
   p->trace.ntrial=0;p->trace.iteration=iter;p->trace.restarted=restarted;
   p->trace.linearvalid=0;
  }
  SMOL_PROFILE_RUN(SP_IMPLICIT_LINEAR,linearerror=filImplicitLinear(sim,krylov,projected && iter==0));
  if(linearerror) {
   if(p->cacheactive) {
   if(filImplicitOperatorFallback(sim)) {
    if(trace) p->trace.basevalid=0;
    p->failure="recovery residual";er=1;break;
   }
    goto retrylinear;
   }
   /* The predictor asks for a tighter inner solve. Exhausting its Krylov
      budget is not a failed physical step if ordinary inexact Newton can
      still proceed. The frozen factors, base residual and noise are valid. */
   if(!projected || iter!=0) {er=1;break;}
   p->projectedfallbacks++;projected=0;p->projecteddefect=DBL_MAX;
   SMOL_PROFILE_RUN(SP_IMPLICIT_LINEAR,linearerror=filImplicitLinear(sim,krylov,0));
   if(linearerror) {er=1;break;}
  }
  /* Optional linearly implicit constrained step. At the initial geometry the
     existing product is I-h M J P, where P removes first-order length change.
     Solving once for the free proposal, then retracting along M G0^T, gives
     the projected semi-implicit update without nested outer Newton solves.
     The actual final forces, lengths and clamp load are reevaluated. A large
     unpreconditioned displacement defect falls through to ordinary Newton,
     with the same cached thermal forces and normal line-search safeguards. */
  cachedtrial=0;
  if(projected && iter==0) {
   FIL_VECTOR_LOOP(p->trial[i]=p->x[i]+p->dx[i]);
   cachedtrial=!filImplicitResidual(sim,p->trial,p->rt);
   p->projecteddefect=cachedtrial?filImplicitMax(p->rt,n):DBL_MAX;
   if(cachedtrial && p->projecteddefect<=projectedtol && filLengthSatisfied(p->length)) {
    memcpy(p->x,p->trial,(size_t)n*sizeof(double));memcpy(p->r,p->rt,(size_t)n*sizeof(double));
    acceptedprojected=1;p->projectedsteps++;
    p->maxprojecteddefect=fmax(p->maxprojecteddefect,p->projecteddefect);break;
   }
   p->projectedfallbacks++;
  }
  norm=filImplicitDot(p->r,p->r,n);alpha=1;
  /* Keep the normal search and existing cached/inner-solve retries first.
     With those exhausted, a large but locally downhill correction may
     need more halvings before the full residual shows a decrease. */
  int trials=p->recovery && !p->cacheactive && p->innereta<=0.00051
      ?FIL_LINE_SEARCH_RECOVERY_TRIALS:FIL_LINE_SEARCH_TRIALS;
  for(j=0;j<trials;j++,alpha*=0.5) {
   int accept;
   double maxresidual=NAN;
   if(j==FIL_LINE_SEARCH_TRIALS) p->extendedsearches++;
   FIL_VECTOR_LOOP(p->trial[i]=p->x[i]+alpha*p->dx[i]);
   if(trace) {
    p->trace.ntrial=j+1;p->trace.trial[j].alpha=alpha;p->trace.trial[j].valid=0;
   }
   if(!(j==0 && cachedtrial) && filImplicitResidual(sim,p->trial,p->rt)) continue;
   next=filImplicitDot(p->rt,p->rt,n);
   accept=next<=(1-1e-4*alpha)*norm;
   if(!accept) {maxresidual=filImplicitMax(p->rt,n);accept=maxresidual<=p->tolerance;}
   if(trace) {
    p->trace.trial[j].valid=1;p->trace.trial[j].merit=0.5*next;
    /* A sufficient merit decrease needs no additional max scan. */
    p->trace.trial[j].maxresidual=maxresidual;
   }
   if(accept) {
    if(j>=FIL_LINE_SEARCH_TRIALS) p->extendedaccepts++;
    break;
   }
  }
  if(j==trials) {
   if(trace && p->trace.nstalled<8) {
    int k=p->trace.nstalled++;
    p->trace.stalled[k].valid=p->trace.linearvalid;
    p->trace.stalled[k].cached=p->trace.usedcached;p->trace.stalled[k].iteration=iter;
    p->trace.stalled[k].merit=0.5*norm;p->trace.stalled[k].estimate=p->trace.gmresestimate;
    p->trace.stalled[k].target=p->trace.gmrestarget;p->trace.stalled[k].maxcorrection=filImplicitMax(p->dx,n);
   }
   if(p->cacheactive) {
    if(filImplicitOperatorFallback(sim)) {
     if(trace) p->trace.basevalid=0;
     p->failure="recovery residual";er=1;break;
    }
    goto retrylinear;
   }
   if(p->recovery && p->innereta>0.00051) {
    p->innereta*=0.1;p->probesize*=0.1;p->innerretries++;projected=0;cachedtrial=0;
    if(filImplicitResidual(sim,p->x,p->r)) {
     if(trace) p->trace.basevalid=0;
     p->failure="recovery residual";er=1;break;
    }
    filImplicitFreezeLength(sim);
    p->probevalid=!filOperatorGeometryBuild(sim,&p->probeoperator);
    goto retrylinear;
   }
   p->failure="Newton backtracking";
   er=1;break;
  }
  memcpy(p->x,p->trial,(size_t)n*sizeof(double));memcpy(p->r,p->rt,(size_t)n*sizeof(double));
  /* Allow one reference-operator Newton phase if cached corrections consume
     their budget. Keep the accepted geometry and the same thermal forces. */
  if(iter==limit-1 && p->cached && !p->cachedblocked && filImplicitMax(p->r,n)>p->tolerance) {
   p->cacheactive=0;p->cachedblocked=1;p->operatorfallbacks++;projected=0;iter=-1;
  }
 }
 p->lastresidual=filImplicitMax(p->r,n);
 if((er || (!acceptedprojected && p->lastresidual>p->tolerance)) && p->recovery && !restarted) {
  restarted=1;p->newtonrestarts++;er=0;projected=0;acceptedprojected=0;
  p->innereta=0.005;p->probesize=1e-10;p->cachedblocked=0;p->cacheactive=0;
  memset(p->x,0,(size_t)n*sizeof(double));
  if(!filImplicitResidual(sim,p->x,p->r)) goto restartnewton;
  if(trace) {p->trace.basevalid=0;p->trace.ntrial=0;}
 }
 if(er || (!acceptedprojected && p->lastresidual>p->tolerance)) {
  if(!er) p->failure="Newton iteration limit";
  return 1;
 }
 /* Last residual evaluation installed the accepted state and refreshed contacts. */
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;
  if(fil->filtype->dynamics==FDnone) continue;
  /* The bound uses material azimuth, so transport the accepted first-frame
     normal, not an old vector that may have become almost parallel to the
     current tangent. This picks an equivalent up vector at this geometry
     and keeps the next step's frame construction away from that pole. */
  if(fil->nseg && filLengthAzimuthEnabled(p->length)) {
   const double localz[3]={0,0,1};
   Sph_QtniRotate(fil->segments[0]->qabs,localz,fil->seg0up);
  }
  for(j=0;j<fil->nseg;j++) fil->roll[j]=fil->segments[j]->ypr[2];
 }
 p->maxcontact=fmax(p->maxcontact,w->contactbound);p->steps++;return 0;
}

/* Restore this attempt's start, not the outer chemical-step snapshot in slot 2.
   Slot 1 can be reused by children after their parent has been restored. */
static void filImplicitRestoreAttempt(simptr sim) {
 struct filamentstericstruct *w=sim->filss->steric;
 if(!w->implicit->attemptsaved) return;
 for(int f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;filamentworkptr fw=fil->filwork;
  if(!fil->nseg || fil->filtype->dynamics==FDnone || !fw) continue;
  for(int j=0;j<=fil->nseg;j++) memcpy(fil->nodes[j],fw->wnodes[1][j],3*sizeof(double));
  memcpy(fil->seg0up,fw->wseg0up[1],3*sizeof(double));
  for(int j=0;j<fil->nseg;j++) {fil->segments[j]->ypr[2]=fw->wroll[1][j];fil->roll[j]=fw->flatnodes[1][j];}
  filNodes2Angles(fil,-1,-1);
 }
}

/* Score a junction neighborhood, not an arbitrary segment or the largest scalar
   equation. Translational entries belong to union roots; count each only once.
   Include the two material-frame rolls in 3D. A substantial far-node error is
   required, so one bad shared mother node cannot incriminate every daughter.
   This scan is used only after ordinary mechanical recovery is exhausted. */
filjunctionptr filImplicitDominantJunction(simptr sim,const double *r,double tolerance,double *fraction) {
 struct filamentstericstruct *w=sim->filss->steric;
 filjunctionptr best=NULL;double total,share=0;int dim=sim->dim,n=w->nnode*(dim==3?4:2);
 *fraction=0;
 if(!r || !(tolerance>0) || !isfinite(tolerance) || sim->filss->nspring) return NULL;
 total=filImplicitDot(r,r,n);
 if(!(total>0) || !isfinite(total) || filImplicitMax(r,n)<=10*tolerance) return NULL;
 for(int j=0;j<sim->filss->njunct;j++) {
  filjunctionptr joint=sim->filss->junctlist[j];filamentptr fil=joint->fil,mother=joint->target;
  double threshold=fil->filtype->implicitdetachfraction,score=0,farerror=0;int indices[8],count=0;
  if(!(threshold>0) || fil->filtype->dynamics!=FDimplicitnetwork || !joint->rigid || joint->bend ||
      !fil->nseg || !mother->nseg || joint->node<1 || joint->node>mother->nseg ||
      fil->stericnodeoffset<0 || mother->stericnodeoffset<0) continue;
  int near=fil->stericnodeoffset+(joint->end=='p'?fil->nseg:0);
  int far=near+(joint->end=='p'?-1:1),root=w->nodes[near].parent,farroot=w->nodes[far].parent;
  for(int d=0;d<dim;d++) {
   indices[count++]=dim*root+d;
   if(farroot!=root) indices[count++]=dim*farroot+d;
   farerror+=r[dim*farroot+d]*r[dim*farroot+d];
  }
  if(dim==3) {
   indices[count++]=dim*w->nnode+(joint->end=='p'?far:near);
   int roll=dim*w->nnode+mother->stericnodeoffset+joint->node-1;
   if(roll!=indices[count-1]) indices[count++]=roll;
  }
  for(int i=0;i<count;i++) score+=r[indices[i]]*r[indices[i]];
  double candidate=fmin(1,score/total);
  if(farerror>=0.05*total && candidate>=threshold && candidate>share) {best=joint;share=candidate;}
 }
 *fraction=share;return best;
}

/* Every attempted model intervention gets a persistent record, even without
   the much larger failure snapshot enabled. Never intervene if ATTEMPT cannot
   be written. COMMIT/ROLLBACK refer to the whole outer chemistry-step interval. */
static int filImplicitDetachLog(simptr sim,const FilImplicitDetachment *a,const char *status) {
 char path[STRCHARLONG+STRCHAR+64];
 const char *base=sim->filss->failurefile[0]?sim->filss->failurefile:"filament_failure";
 int len=snprintf(path,sizeof(path),"%s%s.detachments.log",sim->filepath,base);
 if(len<0 || len>=(int)sizeof(path)) return 1;
 FILE *out=fopen(path,"a");if(!out) return 1;
 int er=fprintf(out,"JUNCTION_DETACH %s id %llu time %.17g h %.17g daughter %s:%s end %c mother %s:%s node %i share %.17g max_residual %.17g\n",
  status,a->serial,sim->time,a->h,a->joint.fil->filtype->ftname,a->joint.fil->filname,a->joint.end,
  a->joint.target->filtype->ftname,a->joint.target->filname,a->joint.node,a->fraction,a->residual)<0;
 if(fclose(out)) er=1;
 if(er) simLog(sim,5,"WARNING: could not record junction-detachment %s in %s\n",status,path);
 return er;
}

/* Node identities/count/order and per-filament thermal arrays do not change.
   Rebuild unions/drag/member lists and invalidate contact pairs because releasing
   a junction also removes its near-junction steric exclusions. */
static int filImplicitDetachRebuild(simptr sim) {
 struct filamentstericstruct *w=sim->filss->steric;
 w->topologyvalid=0;w->skin=-1;
 return filStericPrepareMovement(sim);
}

static int filImplicitDetach(simptr sim,filjunctionptr joint,double fraction) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 if(p->detachused>=p->detachlimit || p->ndetached>=FIL_DETACH_LIMIT) return 1;
 FilImplicitDetachment *a=&p->detached[p->ndetached];
 a->joint=*joint;a->fraction=fraction;a->residual=p->lastresidual;a->h=sim->dt;a->serial=++p->detachserial;
 for(a->listindex=0;a->listindex<sim->filss->njunct && sim->filss->junctlist[a->listindex]!=joint;a->listindex++);
 for(a->targetindex=0;a->targetindex<joint->target->njunct && joint->target->juncts[a->targetindex]!=joint;a->targetindex++);
 if(a->listindex==sim->filss->njunct || a->targetindex==joint->target->njunct || filImplicitDetachLog(sim,a,"ATTEMPT")) return 1;
 p->detachused++;p->ndetached++;
 simLog(sim,5,"WARNING: last-resort junction detachment %llu at time %g: %s:%s end %c from %s:%s node %i; %.3f%% of squared residual. Filaments retained; retrying the same Brownian increment.\n",
  a->serial,sim->time,joint->fil->filtype->ftname,joint->fil->filname,joint->end,
  joint->target->filtype->ftname,joint->target->filname,joint->node,100*fraction);
 filRemoveJunction(joint);
 return filImplicitDetachRebuild(sim);
}

int filImplicitDetachFinish(simptr sim,int restore) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 if(!p || !p->ndetached) return 0;
 if(restore) {
  while(p->ndetached) {
   FilImplicitDetachment *a=&p->detached[p->ndetached-1];
   filamentptr target=a->joint.target;
   filjunctionptr joint=filAddJunction(a->joint.fil,a->joint.end,target,a->joint.node,a->joint.bend);
   if(!joint) {simLog(sim,9,"ERROR: cannot restore tentative junction detachment\n");return 1;}
   *joint=a->joint;
   /* Native add reuses the removed object, appending to both ordered lists.
      Reverse undo plus insertion restores their exact pre-intervention order. */
   memmove(sim->filss->junctlist+a->listindex+1,sim->filss->junctlist+a->listindex,
    (size_t)(sim->filss->njunct-a->listindex-1)*sizeof(filjunctionptr));
   sim->filss->junctlist[a->listindex]=joint;
   memmove(target->juncts+a->targetindex+1,target->juncts+a->targetindex,
    (size_t)(target->njunct-a->targetindex-1)*sizeof(filjunctionptr));
   target->juncts[a->targetindex]=joint;
   filImplicitDetachLog(sim,a,"ROLLBACK");p->detachrollbacks++;p->ndetached--;
  }
  return filImplicitDetachRebuild(sim);
 }
 for(int i=0;i<p->ndetached;i++) {
  filImplicitDetachLog(sim,&p->detached[i],"COMMIT");p->detachments++;
 }
 p->ndetached=0;return 0;
}

/* Save only panel trial state. Actual panel/box geometry is still owned by the
   original outer begin/end transaction. Diagnostic counters never roll back. */
static void filImplicitClampSnapshot(simptr sim,int depth,int restore) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;int n=0;
 size_t offset=(size_t)depth*(sim->srfss?sim->srfss->nforceclamp:0);
 if(!sim->srfss) return;
 for(int s=0;s<sim->srfss->nsrf;s++) for(int j=0;j<sim->srfss->srflist[s]->npanel[PSrect];j++) {
  panelforceclampptr c=sim->srfss->srflist[s]->panels[PSrect][j]->forceclamp;
  if(c) {
   FilImplicitClampState *saved=&p->clamps[offset+n++];
   if(!restore) {saved->clamp=c;saved->state=*c;}
   else {unsigned long long evaluations=c->evaluations,iterations=c->iterations;*c=saved->state;c->evaluations=evaluations;c->iterations=iterations;}
  }
 }
}

/* Stack holds only each waiting right child's thermal forces/roll torques.
   Geometry uses existing per-filament work arrays; no full per-depth network
   copy is needed. All storage is reused and bounded by the configured depth. */
static int filImplicitBridgeAlloc(simptr sim,int depth,int noise) {
 struct filamentstericstruct *w=sim->filss->steric;struct filamentimplicitstruct *p=w->implicit;
 size_t count=noise?(size_t)(depth+1)*4*w->nnode:0,clamps=(size_t)(depth+1)*(sim->srfss?sim->srfss->nforceclamp:0);
 if(count>SIZE_MAX/sizeof(double) || clamps>SIZE_MAX/sizeof(FilImplicitClampState)) return 1;
 if(count>p->bridgecapacity) {double *buffer=(double*)realloc(p->bridge,count*sizeof(double));if(!buffer) return 1;p->bridge=buffer;p->bridgecapacity=count;}
 if(clamps>p->clampcapacity) {void *buffer=realloc(p->clamps,clamps*sizeof(FilImplicitClampState));if(!buffer) return 1;p->clamps=(FilImplicitClampState*)buffer;p->clampcapacity=clamps;}
 return 0;
}

static void filImplicitNoise(simptr sim,double *saved,int mode) {
 struct filamentstericstruct *w=sim->filss->steric;
 for(int f=0;f<w->nfilament;f++) {
  FilStericFilament *record=&w->filaments[f];filamentptr fil=record->fil;
  if(record->nodeoffset<0 || fil->filtype->dynamics==FDnone) continue;
  for(int j=0;j<=fil->nseg;j++) {
   double *right=saved+4*(record->nodeoffset+j);
   for(int d=0;d<3;d++) {
    double *noise=&fil->filwork->thermforce[j][d];
    if(mode==0) right[d]=*noise;
    else if(mode==1) {double parent=right[d],bridge=*noise;right[d]=parent-bridge;*noise=parent+bridge;}
    else *noise=right[d];
   }
   if(j<fil->nseg) {
    double *noise=&fil->filwork->thermtorque[j];
    if(mode==0) right[3]=*noise;
    else if(mode==1) {double parent=right[3],bridge=*noise;right[3]=parent-bridge;*noise=parent+bridge;}
    else *noise=right[3];
   }
  }
  fil->filwork->thermtime=sim->time;
 }
}

static int filImplicitInterval(simptr sim,int workers,int depth) {
 struct filamentstericstruct *w=sim->filss->steric;struct filamentimplicitstruct *p=w->implicit;
 double h=sim->dt;int er,terminal,trace=sim->filss->failurefile[0]!=0;
 unsigned long long newton=p->newton,krylov=p->krylov;
 filjunctionptr detach=NULL;double fraction=0;
retry:
 filImplicitClampSnapshot(sim,depth,0);
 er=filImplicitTryStep(sim,workers);
 if(trace) {
  FilFailureAttempt *a=&p->history[p->historynext];
  *a=(FilFailureAttempt){sim->time,h,p->lastresidual,p->newton-newton,p->krylov-krylov,er?p->failure:NULL,depth};
  p->historynext=(p->historynext+1)%FIL_FAILURE_HISTORY;
  if(p->historycount<FIL_FAILURE_HISTORY) p->historycount++;
 }
 if(!er) return 0;
 terminal=!p->recovery || depth>=p->maxdepth || !p->attemptsaved;
 if(terminal && p->detachfraction>0 && p->detachused<p->detachlimit && p->trace.basevalid && p->failure &&
     (!strcmp(p->failure,"Newton backtracking") || !strcmp(p->failure,"Newton iteration limit") || !strcmp(p->failure,"GMRES iteration limit")))
  detach=filImplicitDominantJunction(sim,p->r,p->tolerance,&fraction);
 if(trace && terminal) filFailureDump(sim,depth);
 p->rejected++;filImplicitRestoreAttempt(sim);filImplicitClampSnapshot(sim,depth,1);
 if(detach) {
  if(filImplicitDetach(sim,detach,fraction)) return 1;
  detach=NULL;newton=p->newton;krylov=p->krylov;
  goto retry;
 }
 if(terminal) return 1;
 if(filImplicitBridgeAlloc(sim,p->maxdepth,1)) {
  p->failure="Brownian-bridge workspace allocation";
  if(trace) {p->trace.basevalid=0;filFailureDump(sim,depth);}
  return 1;
 }
 /* Conditional bridge: F_left=F_parent+B, F_right=F_parent-B, where B is
    sampled at parent h. Each child has the half-step variance, and their
    increments sum to the already sampled parent increment. Never reject/redraw
    the parent, and never repeat the interval's chemistry. */
 filImplicitSplitNoise(sim,workers,p->bridge+(size_t)depth*4*w->nnode);
 p->bisections++;if(depth+1>p->useddepth) p->useddepth=depth+1;
 sim->dt=h*0.5;er=filImplicitInterval(sim,workers,depth+1);
 if(!er) {
  filImplicitNoise(sim,p->bridge+(size_t)depth*4*w->nnode,2);
  er=filImplicitInterval(sim,workers,depth+1);
 }
 sim->dt=h;return er;
}

/* right has four doubles per stored node; sim->dt is the parent interval.
   Internal utility also permits direct increment/variance regression oracles. */
void filImplicitSplitNoise(simptr sim,int workers,double *right) {
 filImplicitNoise(sim,right,0);
 SMOL_PROFILE_RUN(SP_THERMAL,filPrepareNetworkThermal(sim,workers,1));
 filImplicitNoise(sim,right,1);
}

void filImplicitRecoveryStats(simptr sim,unsigned long long *inner,unsigned long long *splits,unsigned long long *rejected,int *depth) {
 struct filamentimplicitstruct *p=sim->filss && sim->filss->steric?sim->filss->steric->implicit:NULL;
 if(inner) *inner=p?p->innerretries:0;
 if(splits) *splits=p?p->bisections:0;
 if(rejected) *rejected=p?p->rejected:0;
 if(depth) *depth=p?p->useddepth:0;
}

int filImplicitStep(simptr sim,int workers) {
 struct filamentstericstruct *w=sim->filss->steric;struct filamentimplicitstruct *p;
 int n,er;double h=sim->dt;
 if(w->nnode>INT_MAX/(sim->dim+1)) return 1;
 n=w->nnode*(sim->dim==3?4:2);
 if(!n) return surfforceclampstep(sim) || surfforceclampsolve(sim);
 if(filImplicitAlloc(w,n)) return 1;
 p=w->implicit;p->recovery=1;p->maxdepth=4;
 for(int ft=0;ft<sim->filss->ntype;ft++) {
  filamenttypeptr t=sim->filss->filtypes[ft];
  if(t->dynamics==FDimplicitnetwork) {
   p->recovery=t->implicitrecovery;p->maxdepth=t->implicitbisections;
   p->detachfraction=t->implicitdetachfraction;p->detachlimit=t->implicitdetachlimit;break;
  }
 }
 for(int f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;
  if(fil->nseg && fil->filtype->dynamics!=FDnone && !fil->filwork && !filWorkAlloc(fil,fil->maxseg)) return 1;
 }
 /* Clamp snapshots are needed even when subdivision is disabled. Noise stack
    is allocated once per topology high-water mark and reused on normal steps. */
 if(filImplicitBridgeAlloc(sim,p->recovery?p->maxdepth:0,0)) return 1;
 SMOL_PROFILE_RUN(SP_THERMAL,filPrepareNetworkThermal(sim,workers,1));
 er=filImplicitInterval(sim,workers,0);sim->dt=h;
 if(er) {
  p->failures++;
  simLog(sim,9,"ERROR: implicit_network did not converge (%s; residual %g, tolerance %g, h %g; subdivision limit %d); restored mechanical step.\n",p->failure?p->failure:"mechanical setup",p->lastresidual,p->tolerance,p->lasth,p->recovery?p->maxdepth:0);
 }
 return er;
}

/* Save the outer mechanical interval in the author's existing spare work arrays.
   Chemistry is already accepted; if bounded recovery is exhausted, all leaves
   roll back together. Recovery never discards/redraws the parent increment. */
int filImplicitSave(simptr sim,int restore) {
 struct filamentstericstruct *w=sim->filss->steric;int f,j;
 if(restore) {if(filImplicitDetachFinish(sim,1)) return 1;}
 else if(w->implicit) {
  if(w->implicit->ndetached) return 1;
  w->implicit->detachused=0;
 }
 if(!restore && surfforceclampbegin(sim)) return 1;
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;filamentworkptr fw;
  if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
  if(!fil->filwork && !filWorkAlloc(fil,fil->maxseg)) return 1;
  fw=fil->filwork;
  for(j=0;j<=fil->nseg;j++)
   memcpy(restore?fil->nodes[j]:fw->wnodes[2][j],restore?fw->wnodes[2][j]:fil->nodes[j],3*sizeof(double));
  memcpy(restore?fil->seg0up:fw->wseg0up[2],restore?fw->wseg0up[2]:fil->seg0up,3*sizeof(double));
  for(j=0;j<fil->nseg;j++) {
   if(restore) {fil->segments[j]->ypr[2]=fw->wroll[2][j];fil->roll[j]=fw->flatnodes[2][j];}
   else {fw->wroll[2][j]=fil->segments[j]->ypr[2];fw->flatnodes[2][j]=fil->roll[j];}
  }
  if(restore) filNodes2Angles(fil,-1,-1);
 }
 if(restore) {
  if(surfforceclampend(sim,0)) return 1;
  filStericOrdinaryForces(sim,w->workersused,0);
  if(filStericEnabled(sim)) return filStericForces(sim);
 }
 return 0;
}

void filImplicitReport(simptr sim) {
 struct filamentimplicitstruct *p=sim->filss->steric->implicit;
 if(!p) return;
 simLog(sim,2,"  implicit_network: %llu accepted steps, %llu Newton iterations, %llu Krylov iterations, %llu failures; last residual %g (length units)\n",p->steps,p->newton,p->krylov,p->failures,p->lastresidual);
 simLog(sim,2,"  largest accepted contact relaxation factor %g; largest attempted h*mobility*force_length %g\n",p->maxcontact,p->maxstretch);
 simLog(sim,2,"  implicit residual evaluations %llu; banded setups %llu, applications %llu, diagonal fallbacks %llu\n",p->residuals,p->precondbuilds,p->precondapplies,p->precondfallbacks);
 if(p->recovery) simLog(sim,2,"  implicit recovery: %llu stricter inner solves, %llu Newton restarts, %llu limited probes, %llu rejected attempts, %llu Brownian-bridge splits; maximum depth %d/%d\n",p->innerretries,p->newtonrestarts,p->probereductions,p->rejected,p->bisections,p->useddepth,p->maxdepth);
 if(p->extendedsearches) simLog(sim,2,"  extended Newton line searches: %llu entered, %llu accepted a smaller correction\n",p->extendedsearches,p->extendedaccepts);
 if(p->detachfraction>0) simLog(sim,2,"  last-resort junction detachments: %llu committed, %llu rolled back; limit %i per outer step, residual share >= %g\n",p->detachments,p->detachrollbacks,p->detachlimit,p->detachfraction);
 if(p->projectedsteps || p->projectedfallbacks)
  simLog(sim,2,"  projected semi-implicit: %llu accepted predictors, %llu Newton fallbacks; largest accepted defect %g, last attempted defect %g (length units)\n",p->projectedsteps,p->projectedfallbacks,p->maxprojecteddefect,p->projecteddefect);
 if(p->projectlength) filLengthReport(sim,p->length);
 if(p->cached || p->forceoperator) {
  simLog(sim,2,"  cached Jacobian: %llu finite-difference fallback phases\n",p->operatorfallbacks);
  filOperatorReport(sim,p->forceoperator);
 }
 if(sim->srfss && sim->srfss->nforceclamp) for(int s=0;s<sim->srfss->nsrf;s++) {
  surfaceptr surf=sim->srfss->srflist[s];
  for(int j=0;j<surf->npanel[PSrect];j++) {
   panelptr pnl=surf->panels[PSrect][j];panelforceclampptr c=pnl->forceclamp;
   if(c) simLog(sim,2,"  force_clamp %s:%s position %g, target %g, reaction %g, error %g; %llu contact reductions\n",
    surf->sname,pnl->pname,pnl->point[0][(int)pnl->front[1]],c->force,c->reaction,c->reaction-c->force,c->evaluations);
  }
 }

}
