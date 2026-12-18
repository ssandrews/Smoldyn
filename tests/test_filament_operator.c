/* Independent directional-difference checks of cached derivatives against the
   existing nonlinear force functions, including propagated material frames. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <stdint.h>
#include "smoldyn.h"
#include "smoldynfuncs.h"
#include "smolfilamentsteric.h"
#include "filament_test_compat.h"
#include "Sphere.h"
#undef CHECK
#define CHECK(c) do {if(!(c)) {fprintf(stderr,"FAIL operator line %d: %s\n",__LINE__,#c);exit(1);}} while(0)
filamenttypeptr filAddFilamentType(simptr sim,const char *name);
filamentworkptr filWorkAlloc(filamentptr fil,int n);
int filAddSegment(filamentptr fil,const double *x,double len,const double *angle,double thickness,char end);
void filNodes2Angles(filamentptr fil,int lo,int hi);
filamenttypeptr filtypeReadString(simptr sim,ParseFilePtr pfp,filamenttypeptr type,const char *word,char *line);
static uint64_t physical_hash(simptr sim) {
 struct filamentstericstruct *w=sim->filss->steric;uint64_t h=1469598103934665603ULL;int f,j,k,a;
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
  for(j=0;j<=fil->nseg;j++) for(a=0;a<2;a++) {
   const unsigned char *bytes=(const unsigned char*)(a?fil->filwork->forces[j]:fil->nodes[j]);
   for(k=0;k<(int)(3*sizeof(double));k++) {h^=bytes[k];h*=1099511628211ULL;}
  }
  for(j=0;j<fil->nseg;j++) {
   const unsigned char *bytes=(const unsigned char*)fil->segments[j]->qabs;
   for(k=0;k<(int)(4*sizeof(double));k++) {h^=bytes[k];h*=1099511628211ULL;}
  }
 }
 return h;
}
static simptr scene(int dim) {
 simptr sim=simalloc("");int d;char line[64];CHECK(sim);CHECK(!simsetdim(sim,dim));Simsetrandseed(sim,31);sim->dt=1e-4;
 for(d=0;d<dim;d++) {sprintf(line,"%c -1 1 r","xyz"[d]);CHECK(!simreadstring(sim,NULL,"boundaries",line));}
 return sim;
}
static filamenttypeptr type(simptr sim,const char *name,int elastic) {
 filamenttypeptr t=filAddFilamentType(sim,name);CHECK(t);t->dynamics=FDimplicitnetwork;t->klen=elastic?10000:-1;
 t->stdlen=0.01;t->mobility=1;t->kT=0;t->brownian=0;t->kypr[0]=0.4;t->kypr[1]=0.7;t->kypr[2]=0.9;
 t->stdypr[0]=0.02;t->stdypr[1]=-0.04;t->stdypr[2]=0.03;return t;
}
static filamentptr chain(filamenttypeptr t,int n,int elastic) {
 filamentptr fil=filAddFilament(t,NULL);double x[3]={-0.1,0.2,0.01},a[3]={0.3,0.2,0.4};int j;CHECK(fil);
 for(j=0;j<n;j++) {
  if(j) {a[0]=0.15;a[1]=-0.1;a[2]=0.2;}
  if(t->filss->sim->dim==2) a[1]=a[2]=0;
  CHECK(!filAddSegment(fil,j?NULL:x,t->stdlen*(elastic?1+0.02*j:1),a,1,'b'));
 }
 filNodes2Angles(fil,-1,-1);return fil;
}
static void prepare(simptr sim) {
 struct filamentstericstruct *w;int f,j;CHECK(!filStericPrepare(sim));CHECK(!filStericPrepareMovement(sim));w=sim->filss->steric;
 for(f=0;f<w->nfilament;f++) {
  filamentptr fil=w->filaments[f].fil;if(!fil->nseg) continue;
  CHECK(filWorkAlloc(fil,fil->maxseg));
  for(j=0;j<=fil->nseg;j++) memcpy(fil->filwork->wnodes[1][j],fil->nodes[j],3*sizeof(double));
  memcpy(fil->filwork->wseg0up[1],fil->seg0up,3*sizeof(double));
  for(j=0;j<fil->nseg;j++) fil->filwork->wroll[1][j]=fil->segments[j]->ypr[2];
 }
 CHECK(!surfforceclampbegin(sim));
}
static void flow(simptr sim,double *out) {
 struct filamentstericstruct *w=sim->filss->steric;int i,d,dim=sim->dim;
 CHECK(!surfforceclampsolve(sim));filStericOrdinaryForces(sim,1,0);if(filStericEnabled(sim)) CHECK(!filStericForces(sim));
 memset(out,0,(size_t)w->nnode*(dim==3?4:2)*sizeof(double));
 for(i=0;i<w->nnode;i++) {
  FilStericNode *n=&w->nodes[i];filamentptr fil=n->fil;filamenttypeptr t=fil->filtype;filStericNodeForce(sim,i,1);
  if(n->parent==i && !n->fixed) for(d=0;d<dim;d++) out[dim*i+d]=sim->dt*n->force[d]/n->drag;
  if(dim==3 && n->node<fil->nseg && t->dynamics!=FDnone)
   out[dim*w->nnode+i]=sim->dt*t->stdlen*t->mobility*fil->nodemobility[n->node?1:0]*fil->filwork->torques[n->node];
 }
}
static void install(simptr sim,const double *v,double eps) {
 struct filamentstericstruct *w=sim->filss->steric;int f,j,d,dim=sim->dim;
 for(f=0;f<w->nfilament;f++) {
  FilStericFilament *r=&w->filaments[f];filamentptr fil=r->fil;double axis[3];if(r->nodeoffset<0 || fil->filtype->dynamics==FDnone) continue;
  for(j=0;j<=fil->nseg;j++) {
   int root=w->nodes[r->nodeoffset+j].parent;FilStericNode *base=&w->nodes[root];
   for(d=0;d<dim;d++) fil->nodes[j][d]=base->fil->filwork->wnodes[1][base->node][d]+eps*v[dim*root+d];
  }
  if(dim==3) {
   for(d=0;d<3;d++) axis[d]=fil->filwork->wnodes[1][1][d]-fil->filwork->wnodes[1][0][d];
   Sph_RotateVectorAxisAngle(fil->filwork->wseg0up[1],axis,eps*v[dim*w->nnode+r->nodeoffset]/fil->filtype->stdlen,fil->seg0up);
   for(j=1;j<fil->nseg;j++) fil->segments[j]->ypr[2]=fil->filwork->wroll[1][j]+eps*v[dim*w->nnode+r->nodeoffset+j]/fil->filtype->stdlen;
  }
 }
 for(f=0;f<w->nfilament;f++) if(w->filaments[f].fil->filtype->dynamics!=FDnone) filNodes2Angles(w->filaments[f].fil,-1,-1);
}
static void oracle(simptr sim,int project,const char *label) {
 struct filamentstericstruct *w;struct filamentoperatorstruct *op=NULL;struct filamentconstraintstruct *length=NULL;
 double *buf,*v,*got,*plus,*minus,*diagonal,*tmp,maximum=0,scale=0;int n,i,d,pass;
 prepare(sim);w=sim->filss->steric;n=w->nnode*(sim->dim==3?4:2);buf=(double*)calloc((size_t)n*7,sizeof(double));CHECK(buf);
 v=buf;got=v+n;plus=got+n;minus=plus+n;diagonal=minus+n;tmp=diagonal+n;
 flow(sim,plus);
 for(i=0;i<n;i++) diagonal[i]=1;
 if(project) {CHECK(!filLengthPrepare(sim,&length));CHECK(!filLengthFreeze(sim,length,diagonal));}
 CHECK(!filOperatorBuild(sim,&op,1));
 for(pass=0;pass<4;pass++) {
  double eps=1e-6;unsigned long long rebuilds=w->rebuilds,evaluations=w->evaluations;uint64_t physical=physical_hash(sim);
  for(i=0;i<n;i++) v[i]=0.02*sin(3*i+pass+1);
  for(i=0;i<w->nnode;i++) if(w->nodes[i].parent!=i || w->nodes[i].fixed) for(d=0;d<sim->dim;d++) v[sim->dim*i+d]=0;
  if(project) {CHECK(!filLengthTangent(sim,length,v,tmp));memcpy(v,tmp,(size_t)n*sizeof(double));}
  CHECK(!filOperatorApply(sim,op,v,got));CHECK(w->rebuilds==rebuilds && w->evaluations==evaluations);CHECK(physical_hash(sim)==physical);
  install(sim,v,eps);flow(sim,plus);install(sim,v,-eps);flow(sim,minus);
  for(i=0;i<n;i++) {double expected=(plus[i]-minus[i])/(2*eps);maximum=fmax(maximum,fabs(got[i]-expected));scale=fmax(scale,fabs(expected));}
  install(sim,v,0);
 }
 printf("%s dim %i: max derivative error %.9g, scale %.9g\n",label,sim->dim,maximum,scale);
 CHECK(maximum<1e-7+3e-5*scale);
 filOperatorFree(op);filLengthFree(length);free(buf);simfree(sim);
}
static void bent_network(int dim,int elastic,int clamp) {
 simptr sim=scene(dim);filamenttypeptr t=type(sim,"actin",elastic);filamentptr fil=chain(t,7,elastic),daughter;double angle[3]={1.1,0.3,0.6};
 if(dim==2) angle[1]=angle[2]=0;
 t->branchsegments=3;t->branchforceangle=0.12;t->branchforceazimuth=0.23;daughter=filAddBranch(sim,fil,3,angle,1,NULL);CHECK(daughter);
 daughter->nodes[1][1]+=0.0002;filNodes2Angles(daughter,-1,-1);fil->nodemobility[0]=0;fil->nodemobility[2]=0.3;
 if(!elastic) {
  /* Perturbed daughter length must remain feasible for the tangent oracle. */
  double delta[3],norm=0;int d;for(d=0;d<dim;d++) {delta[d]=daughter->nodes[1][d]-daughter->nodes[0][d];norm+=delta[d]*delta[d];}
  for(d=0;d<dim;d++) daughter->nodes[1][d]=daughter->nodes[0][d]+0.01*delta[d]/sqrt(norm);
  for(int j=1;j<daughter->nseg;j++) {norm=0;for(d=0;d<dim;d++) {delta[d]=daughter->nodes[j+1][d]-daughter->nodes[j][d];norm+=delta[d]*delta[d];}for(d=0;d<dim;d++) daughter->nodes[j+1][d]=daughter->nodes[j][d]+0.01*delta[d]/sqrt(norm);}
  filNodes2Angles(daughter,-1,-1);
 }
 if(clamp) {
  surfaceptr wall=surfaddsurface(sim,"wall");double pars[5]={-0.09,-0.5,-0.5,1,1};CHECK(wall);
  if(dim==2) {pars[0]=-0.09;pars[1]=-0.5;pars[2]=1;}
  CHECK(!surfaddpanel(wall,dim,PSrect,"+0",pars,"floor"));t->confinesrf=wall;t->confineforce=1000;
  if(dim==3) {
   double top[5]={-0.5,-0.5,clamp>=2?0.015:0.1,1,1};panelptr pnl;
   CHECK(!surfaddpanel(wall,dim,PSrect,"-2",top,"ceiling"));pnl=wall->panels[PSrect][1];
   CHECK(!surfsetforceclamp(pnl,1,clamp==3?1e6:10,1e-10,clamp==3?0.009:-0.9,0.9));
   if(clamp==2) CHECK(!surfsetforceclampapproach(pnl,0.1,0));
   if(clamp==3) CHECK(!surfsetforceclampapproach(pnl,0.1,1));
  }
 }
 oracle(sim,!elastic,clamp==3?"active travel stop wall":clamp==2?"frozen approach wall with trial contacts":clamp?"bending/roll/branch/wall/clamp":"bending/roll/branch/stretch");
}
static void contacts(int dim) {
 simptr sim=scene(dim);filamenttypeptr t=type(sim,"actin",0),fixed=type(sim,"fixed",0);filamentptr a=chain(t,1,0),b=chain(fixed,1,0);int j,d;
 fixed->dynamics=FDnone;t->kypr[0]=t->kypr[1]=t->kypr[2]=0;t->stericradius=fixed->stericradius=0.0035;
 t->sterick=fixed->sterick=4000;t->stericskin=fixed->stericskin=0.002;
 for(j=0;j<2;j++) for(d=0;d<3;d++) {a->nodes[j][d]=d==0?j*0.01:0;b->nodes[j][d]=d==0?0.003:d==1?0.004+(dim==2?j*0.01:0):dim==3?-0.005+j*0.01:0;}
 filNodes2Angles(a,-1,-1);filNodes2Angles(b,-1,-1);oracle(sim,1,"capsule closest-feature/normal/weight derivatives");
}
static void trimmed_contact(int dim,int elastic) {
 simptr sim=scene(dim);filamenttypeptr t=type(sim,"actin",elastic);filamentptr mother=chain(t,5,0);double angle[3]={0.05,0.03,0.2};int j,d;
 t->branchsegments=3;t->branchforceangle=0.12;t->branchforceazimuth=0.23;
 for(j=0;j<=5;j++) for(d=0;d<3;d++) mother->nodes[j][d]=d==0?j*0.01:0;
 filNodes2Angles(mother,-1,-1);if(dim==2) angle[1]=angle[2]=0;
 CHECK(filAddBranch(sim,mother,2,angle,1,NULL));
 t->stericradius=0.0035;t->sterick=4000;t->stericskin=0.002;
 oracle(sim,!elastic,elastic?"moving elastic trim bounds and capsule force weights":"trimmed mother/daughter capsule and azimuth fade");
}
static void parser(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",0),other;char value[64];
 CHECK(t->branchazimuthspring==FASharmonic);
 strcpy(value,"periodic");CHECK(filtypeReadString(sim,NULL,t,"branch_azimuth_spring",value));CHECK(t->branchazimuthspring==FASperiodic);
 strcpy(value,"periodic_soft");CHECK(filtypeReadString(sim,NULL,t,"branch_azimuth_spring",value));CHECK(t->branchazimuthspring==FASperiodicsoft);
 strcpy(value,"harmonic extra");CHECK(!filtypeReadString(sim,NULL,t,"branch_azimuth_spring",value));CHECK(t->branchazimuthspring==FASperiodicsoft);
 strcpy(value,"harmonic");CHECK(filtypeReadString(sim,NULL,t,"branch_azimuth_spring",value));CHECK(t->branchazimuthspring==FASharmonic);
 CHECK(t->branchazimuthsoften==0);
 strcpy(value,"0.7853981633974483");CHECK(filtypeReadString(sim,NULL,t,"branch_azimuth_soften_angle",value));
 CHECK(fabs(t->branchazimuthsoften-0.5)<1e-15);
 strcpy(value,"0.01");CHECK(!filtypeReadString(sim,NULL,t,"branch_azimuth_soften_angle",value));
 strcpy(value,"0 extra");CHECK(!filtypeReadString(sim,NULL,t,"branch_azimuth_soften_angle",value));
 CHECK(fabs(t->branchazimuthsoften-0.5)<1e-15);
 strcpy(value,"0");CHECK(filtypeReadString(sim,NULL,t,"branch_azimuth_soften_angle",value));CHECK(t->branchazimuthsoften==0);
 strcpy(value,"cached");CHECK(filtypeReadString(sim,NULL,t,"implicit_jacobian",value));CHECK(t->implicitjacobian==1);
 strcpy(value,"invalid");CHECK(!filtypeReadString(sim,NULL,t,"implicit_jacobian",value));CHECK(t->implicitjacobian==1);
 other=type(sim,"other",0);CHECK(filStericValidate(sim));other->implicitjacobian=1;CHECK(!filStericValidate(sim));
 t->dynamics=FDeuler;CHECK(filStericValidate(sim));simfree(sim);puts("PASS cached option parsing and matching-method validation");
}
/* The old torque jumps when the angular error crosses a half turn. Test
   both sides, the small-angle stiffness, and the full cached Jacobian at
   the wrap itself, where centered probes sample opposite wrapped phases. */
static void periodic_azimuth(int elastic) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",elastic);
 filamentptr mother=chain(t,3,elastic),daughter;filjunctionptr joint;
 double angle[3]={1.1,0.3,0.6},phi,pi=acos(-1),eps=1e-8,jump[3]={0,0,0},small[3]={0,0,0};
 double plus[32],minus[32];int mode,i,n;
 t->branchsegments=1;t->branchforceangle=0.01847;t->branchforceazimuth=0.76;
 daughter=filAddBranch(sim,mother,1,angle,1,NULL);CHECK(daughter);
 joint=daughter->endjunct[0];phi=filBranchAzimuth(mother,1,daughter);CHECK(phi>=0);
 prepare(sim);n=4*sim->filss->steric->nnode;CHECK(n<=32);
 for(mode=FASharmonic;mode<=FASperiodicsoft;mode++) {
  t->branchazimuthspring=mode;
  joint->azim0=fmod(phi+pi+eps,2*pi);flow(sim,plus);
  joint->azim0=fmod(phi+pi-eps,2*pi);flow(sim,minus);
  for(i=0;i<n;i++) jump[mode]=fmax(jump[mode],fabs(plus[i]-minus[i]));
  joint->azim0=fmod(phi+2*pi+1e-5,2*pi);flow(sim,plus);
  joint->azim0=fmod(phi+2*pi-1e-5,2*pi);flow(sim,minus);
  for(i=0;i<n;i++) small[mode]=fmax(small[mode],fabs(plus[i]-minus[i]));
 }
 CHECK(jump[0]>0.01 && jump[1]<1e-8 && small[0]>1e-8);
 CHECK(fabs(small[1]/small[0]-1)<1e-8);
 CHECK(jump[2]<1e-13 && fabs(small[2]/small[0]-1)<1e-8);
 printf("Azimuth wrap displacement jump: harmonic %.9g, periodic %.9g\n",jump[0],jump[1]);
 t->branchazimuthspring=FASperiodic;
 joint->azim0=fmod(phi+pi,2*pi);
 oracle(sim,!elastic,"periodic azimuth derivative across +/-pi");
}

/* Check force attenuation at the observed fold and the ordinary-angle
   control. Finite differences include the slope of the softening itself. */
static void softened_azimuth(int elastic,double theta,int ordinary) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",elastic);
 filamentptr mother=chain(t,3,0),daughter;
 double angle[3]={theta,0,0},phi,raw[32],soft[32],off[32],r=0,s=0;int i,n;
 t->branchsegments=1;t->branchforceangle=.01847;t->branchforceazimuth=.76;t->branchazimuthspring=FASperiodic;
 daughter=filAddBranch(sim,mother,1,angle,1,NULL);CHECK(daughter);
 phi=filBranchAzimuth(mother,1,daughter);CHECK(phi>=0);
 daughter->endjunct[0]->azim0=fmod(phi+2*acos(-1)-.9461088415,2*acos(-1));
 prepare(sim);n=4*sim->filss->steric->nnode;CHECK(n<=32);
 flow(sim,raw);
 t->branchazimuthsoften=.5;flow(sim,soft);
 t->branchforceazimuth=0;flow(sim,off);t->branchforceazimuth=.76;
 for(i=0;i<n;i++) {r=fmax(r,fabs(raw[i]-off[i]));s=fmax(s,fabs(soft[i]-off[i]));}
 CHECK(r>1e-10);
 if(ordinary) CHECK(!memcmp(raw,soft,(size_t)n*sizeof(double)));
 else if(fabs(sin(theta))<.25) CHECK(s<.04*r);
 else CHECK(fabs(s/r-1)<1e-12); /* at the join to the original law */
 printf("Azimuth force ratio at %.4g rad: %.9g\n",theta,s/r);
 oracle(sim,!elastic,"softened azimuth force derivative");
}
/* The actual seed13/actin.2 node positions from the fixed-length terminal
   diagnostic. Match the saved phase independent of the chosen material-frame
   origin; check the physical force, its phase slope, and the full cached Jv. */
static void fixed_half_turn(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",0);
 filamentptr mother=chain(t,2,0),daughter;filjunctionptr joint;
 const double xyz[5][3]={
  {.39709006389395496,-.095664770730745433,-2.0081976932260437},
  {.39722329168531095,-.095542063059741972,-1.9981993336888686},
  {.39593544639598921,-.094714856250238386,-1.9883171687643055},
  {.39331491290963444,-.099119963553279941,-1.9897185787852401},
  {.39028043986242927,-.1045749622101248,-1.9819060911414479}};
 double angle[3]={.57656722771268476,0,0},err=-3.0691425864208961,pi=acos(-1),reference,phi;
 double off[40],f0[40],plus[40],minus[40],force[2]={0,0},slope[2]={0,0},eps=1e-6;
 int i,n,m;
 {char z[]="z -3 2 r";CHECK(!simreadstring(sim,NULL,"boundaries",z));}
 for(i=0;i<3;i++) memcpy(mother->nodes[i],xyz[i],sizeof(xyz[i]));
 filNodes2Angles(mother,-1,-1);
 t->branchsegments=2;t->branchforceangle=.01847;t->branchforceazimuth=.76;t->branchazimuthsoften=.5;
 daughter=filAddBranch(sim,mother,0,angle,1,NULL);CHECK(daughter && daughter->nseg==2);
 memcpy(daughter->nodes[0],xyz[1],sizeof(xyz[1]));
 memcpy(daughter->nodes[1],xyz[3],sizeof(xyz[3]));
 memcpy(daughter->nodes[2],xyz[4],sizeof(xyz[4]));
 filNodes2Angles(daughter,-1,-1);joint=daughter->endjunct[0];
 phi=filBranchAzimuth(mother,0,daughter);CHECK(phi>=0);reference=fmod(phi-err+2*pi,2*pi);
 joint->azim0=reference;CHECK(filBranchDazim(joint,&phi));CHECK(fabs(phi-err)<1e-12);
 t->constrainttol=1e-8;sim->dt=6.25e-6;
 prepare(sim);n=4*sim->filss->steric->nnode;CHECK(n<=40);
 t->branchforceazimuth=0;flow(sim,off);t->branchforceazimuth=.76;
 for(m=0;m<2;m++) {
  t->branchazimuthspring=m?FASperiodicsoft:FASperiodic;
  joint->azim0=reference;flow(sim,f0);
  joint->azim0=fmod(reference+2*pi+eps,2*pi);flow(sim,plus);
  joint->azim0=fmod(reference+2*pi-eps,2*pi);flow(sim,minus);
  for(i=0;i<n;i++) {
   force[m]=fmax(force[m],fabs(f0[i]-off[i]));
   slope[m]=fmax(slope[m],fabs(plus[i]-minus[i])/(2*eps));
  }
 }
 CHECK(force[0]>1e-6 && slope[0]>1e-5);
 CHECK(force[1]/force[0]>.001 && force[1]/force[0]<.0015);
 CHECK(slope[1]/slope[0]>.0035 && slope[1]/slope[0]<.0045);
 printf("Saved fixed branch: force ratio %.9g, azimuth slope ratio %.9g\n",force[1]/force[0],slope[1]/slope[0]);
 joint->azim0=reference;
 oracle(sim,1,"soft half-turn derivative on saved fixed-length branch");
}
/* Geometry from the reproduced elastic failure: the former 1e-9 um probe
   crosses an endpoint feature and underestimates the contact derivative. */
static void near_parallel_contact(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",1);
 filamentptr a=chain(t,1,1),b=chain(t,1,1);struct filamentoperatorstruct *op=NULL;
 double points[4][3]={{-.21320958120992076,-.29122679555372277,-1.8950034063681469},
  {-.2046840398104475,-.2885602710368011,-1.8904576613739605},
  {-.21372233550207131,-.29493269668099792,-1.8891811655022261},
  {-.20515975889429075,-.29225071920811047,-1.8846127171469151}};
 double v[16]={0},got[16],base[16],plus[16],minus[16],limit,error=0,scale=0,naive=0;int i;
 {char boundary[]="z -2 2 r";CHECK(!simreadstring(sim,NULL,"boundaries",boundary));}
 t->kypr[0]=t->kypr[1]=t->kypr[2]=0;t->stericradius=.0035;t->sterick=4000;t->stericskin=.002;
 for(i=0;i<2;i++) {memcpy(a->nodes[i],points[i],3*sizeof(double));memcpy(b->nodes[i],points[i+2],3*sizeof(double));}
 filNodes2Angles(a,-1,-1);filNodes2Angles(b,-1,-1);prepare(sim);flow(sim,base);v[5]=1;
 CHECK(!filOperatorBuild(sim,&op,1));CHECK(!filOperatorApply(sim,op,v,got));
 limit=filOperatorProbeLimit(sim,op,v,1e-9);CHECK(limit<1e-10 && limit>=1e-12);
 install(sim,v,1e-12);flow(sim,plus);install(sim,v,-1e-12);flow(sim,minus);
 for(i=0;i<16;i++) {double expected=(plus[i]-minus[i])/2e-12;error=fmax(error,fabs(got[i]-expected));scale=fmax(scale,fabs(expected));}
 CHECK(error<.002*scale);
 install(sim,v,1e-9);flow(sim,plus);
 for(i=0;i<16;i++) naive=fmax(naive,fabs((plus[i]-base[i])/1e-9-got[i]));CHECK(naive>.3*scale);
 install(sim,v,limit);flow(sim,plus);error=0;
 for(i=0;i<16;i++) error=fmax(error,fabs((plus[i]-base[i])/limit-got[i]));CHECK(error<.01*scale);
 filOperatorFree(op);simfree(sim);
 printf("PASS actual near-parallel contact: analytic derivative, feature-aware probe %.9g um and formerly inaccurate large probe\n",limit);
}

static void wall_probe(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",1);filamentptr fil=chain(t,1,1);
 surfaceptr wall=surfaddsurface(sim,"wall");struct filamentoperatorstruct *op=NULL;double pars[5]={-.5,-.5,0,1,1},v[8]={0},limit,out[8];
 t->kypr[0]=t->kypr[1]=t->kypr[2]=0;t->stericradius=.0035;t->sterick=4000;t->stericskin=.002;t->confinesrf=wall;t->confineforce=400;
 CHECK(!surfaddpanel(wall,3,PSrect,"+2",pars,"floor"));
 for(int j=0;j<2;j++) {fil->nodes[j][0]=j*.01;fil->nodes[j][1]=0;fil->nodes[j][2]=.0035+1e-10;}
 filNodes2Angles(fil,-1,-1);prepare(sim);flow(sim,out);v[2]=v[5]=-1;
 CHECK(!filOperatorGeometryBuild(sim,&op));limit=filOperatorProbeLimit(sim,op,v,1e-9);
 CHECK(limit<1e-11 && limit>=1e-12);filOperatorFree(op);simfree(sim);
 puts("PASS wall active-set margin limits finite-difference probes without modifying the wall law");
}
static void dynamics_and_fallback(void) {
 int fallback,run,f,j,d;for(fallback=0;fallback<2;fallback++) {
  simptr sims[2];
  for(run=0;run<2;run++) {
   simptr sim=scene(3);filamenttypeptr t=type(sim,"actin",!fallback);filamentptr fil=chain(t,fallback?1:5,!fallback);double angle[3]={1.1,0.3,0.6};
   sims[run]=sim;sim->dt=1e-5;t->implicitjacobian=run;t->implicittol=1e-11;t->implicititerations=30;t->implicitkrylov=100;
   if(fallback) {
    surfaceptr wall=surfaddsurface(sim,"sphere");double pars[6]={0,0,0,0.5,16,16};
    t->kypr[0]=t->kypr[1]=t->kypr[2]=0;t->confinesrf=wall;t->confineforce=100;
    CHECK(!surfaddpanel(wall,3,PSsph,"",pars,"sphere"));
   } else {
    t->branchsegments=2;t->branchforceangle=0.12;t->branchforceazimuth=0.23;CHECK(filAddBranch(sim,fil,2,angle,1,NULL));fil->nodemobility[0]=0;
   }
   for(j=0;j<3;j++) {CHECK(!filDynamics(sim));sim->time+=sim->dt;}
   if(run && fallback) {puts("Nonrectangular-wall reference fallback:");filImplicitReport(sim);}
  }
  for(f=0;f<sims[0]->filss->filtypes[0]->nfil;f++) {
   filamentptr a=sims[0]->filss->filtypes[0]->fillist[f],b=sims[1]->filss->filtypes[0]->fillist[f];
   for(j=0;j<=a->nseg;j++) for(d=0;d<3;d++) CHECK(fabs(a->nodes[j][d]-b->nodes[j][d])<2e-9);
  }
  simfree(sims[0]);simfree(sims[1]);
 }
 puts("PASS elastic cached Newton and automatic unsupported-surface reference fallback");
}
int main(void) {
 int dim,e;for(dim=2;dim<=3;dim++) {for(e=0;e<2;e++) {bent_network(dim,e,0);bent_network(dim,e,1);trimmed_contact(dim,e);if(dim==3) {bent_network(dim,e,2);bent_network(dim,e,3);}}contacts(dim);}parser();dynamics_and_fallback();near_parallel_contact();wall_probe();
 periodic_azimuth(0);periodic_azimuth(1);
 fixed_half_turn();
 for(e=0;e<2;e++) {
  softened_azimuth(e,.225153435352585,0);
  softened_azimuth(e,acos(-1)-.225153435352585,0);
  softened_azimuth(e,acos(-1)/4,0);
  softened_azimuth(e,1.344,1);
 }
 puts("All cached force operator checks passed.");return 0;
}
