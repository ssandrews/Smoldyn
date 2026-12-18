/* Filament capsule contacts. LGPL, as the surrounding Smoldyn sources. */
#ifndef SMOL_FILAMENT_STERIC_H
#define SMOL_FILAMENT_STERIC_H

typedef struct filstericsegment {
  filamentptr fil;
  segmentptr segment;
  int index,mark;
  double reference[6];
  double radius, stiffness;
  double contactrow[2];
} FilStericSegment;

typedef struct filstericpair { int a,b; } FilStericPair;
/* One writer per pair; accumulation retains the original pair order. */
typedef struct filstericcontact {double s,t,normal[3],delta,k;} FilStericContact;

typedef struct filstericnode {
  filamentptr fil;
  int node,parent,fixed;
  double drag,force[3],position[3];
} FilStericNode;

/* Borrowed topology snapshots; positions, forces and mobilities remain live. */
typedef struct filstericfilament {
  filamentptr fil;
  int nseg,nbranch,branchstart,nodeoffset,worknext,thermaloffset;
} FilStericFilament;
typedef struct filstericbranch {filamentptr daughter;int spot,rigid,bend;char end;} FilStericBranch;

struct filamentstericstruct {
  FilStericSegment *segments;
  FilStericPair *pairs;
  FilStericNode *nodes;
  segmentptr *pending;
  FilStericFilament *filaments;
  FilStericBranch *branches;
  int nfilament,maxfilament,nbranch,maxbranch,topologyvalid,workersused;
  struct filamentimplicitstruct *implicit; /* owned nonlinear solver workspace */
  int npending,maxpending,inchemistry,queryerror;
  int nsegment,maxsegment,npair,maxpair,nnode,maxnode;
  double skin,maxradius,maxpenetration,energy,contactbound;
  unsigned long long rebuilds,evaluations,contacts,blockedgrowth,blockedbranches;
  unsigned long long boxgeneration;
  unsigned long long movementrebuilds;
  FilStericContact *contact;
  unsigned char *chemready;
  int maxcontact,maxchemready;
  int workfirst[256],scheduleworkers;
  int *memberfirst,*membernext,maxmember;
  double *thermal;int maxthermal,thermalworkers;
  unsigned long long thermalbatches;
};

double filNodeMobility(const filamentptr fil,int node);
double filContourLength(const filamentptr fil);
int filEndLengthChange(simptr sim,filamentptr fil,int end,double length);
int filParallelEndTransitions(simptr sim,filamenttypeptr type);
int filParallelEndDynamics(simptr sim,filamenttypeptr type);
void filSetThermalForces(filamentptr fil,const double *noise);
void filPrepareNetworkThermal(simptr sim,int workers,int freshnoise);
double filSegRollMobility(const filamentptr fil,int seg);
int filJunctionGeometry(const filjunctionptr joint,int dim,double *tm,double *td,double *lm,double *ld,double *c,double *s,int *ma,int *mb);
int filBranchDazim(const filjunctionptr joint,double *phi);
void filJunctionParams(const filjunctionptr joint,int dim,double *kappa,double *theta,double *kaz,double *kj);
/* Shared azimuth phase for the physical torque and its cached linearization.
   cos(phi/2)^2 is (1+cos(phi))/2, without subtracting nearly equal
   numbers at the half-turn seam. The wrapped angle is supplied by the caller. */
static inline double filJunctionAzimuthPhase(enum FilAzimuthSpring mode,double phi,double *derivative) {
 if(mode==FASharmonic) {
  if(derivative) *derivative=1;
  return phi;
 }
 double s=sin(phi);
 if(mode==FASperiodicsoft) {
  double c=cos(0.5*phi),weight=c*c;
  if(derivative) *derivative=cos(phi)*weight-0.5*s*s;
  return s*weight;
 }
 if(derivative) *derivative=cos(phi);
 return s;
}
/* Optional smooth replacement for 1/q, q = sin(polar angle)^2. Match the
   value and first derivative at onset; the force then vanishes as sin^3
   near either pole. Shared by the physical force and its cached derivative. */
static inline int filJunctionAzimuthWeight(double onset,double s,double *weight,double *slope) {
 double q=s*s,u;
 if(q>=onset) return 0;
 u=q/onset;
 *weight=u*(3-2*u)/onset;
 if(slope) *slope=(3-4*u)/(onset*onset);
 return 1;
}
int filContactOn(const filamentssptr filss);
int filContactForces(simptr sim);

/* Segment pointers live in the original Smoldyn boxes; only contact pairs are cached. */
int filSetBoxLists(simptr sim,int on);
int filBoxesBuild(simptr sim,struct filamentstericstruct *work);
int filImplicitEnabled(const simptr sim);
int filImplicitSave(simptr sim,int restore);
int filImplicitStep(simptr sim,int workers);
void filImplicitSplitNoise(simptr sim,int workers,double *right);
void filImplicitRecoveryStats(simptr sim,unsigned long long *inner,unsigned long long *splits,unsigned long long *rejected,int *depth);
void filImplicitFree(struct filamentstericstruct *work);
void filImplicitReport(simptr sim);
filjunctionptr filImplicitDominantJunction(simptr sim,const double *residual,double tolerance,double *fraction);
int filImplicitDetachFinish(simptr sim,int restore);
/* Optional translational Schwarz blocks; material rotations stay diagonal. */
struct filamentprecondstruct;
int filPrecondBuild(simptr sim,struct filamentprecondstruct **work,const double *diagonal);
void filPrecondApply(simptr sim,struct filamentprecondstruct *work,const double *in,double *out);
void filPrecondFree(struct filamentprecondstruct *work);
/* Cached force derivatives; apply returns h*M*dF, including material torques.
   No coordinates, physical force arrays, noise or spatial index are mutated. */
struct filamentoperatorstruct;
int filOperatorBuild(simptr sim,struct filamentoperatorstruct **work,int workers);
int filOperatorApply(simptr sim,struct filamentoperatorstruct *work,const double *direction,double *out);
int filOperatorGeometryBuild(simptr sim,struct filamentoperatorstruct **work);
double filOperatorProbeLimit(simptr sim,struct filamentoperatorstruct *work,const double *direction,double epsilon);
void filOperatorFree(struct filamentoperatorstruct *work);
void filOperatorReport(simptr sim,struct filamentoperatorstruct *work);
/* Network extension of upstream's negative-force_length/SHAKE convention. */
struct filamentconstraintstruct;
int filLengthEnabled(const simptr sim);
int filLengthPrepare(simptr sim,struct filamentconstraintstruct **work);
int filLengthProject(simptr sim,struct filamentconstraintstruct *work);
int filLengthProjectAzimuth(simptr sim,struct filamentconstraintstruct *work);
int filLengthAzimuthEnabled(const struct filamentconstraintstruct *work);
int filLengthAzimuthNear(const struct filamentconstraintstruct *work);
int filLengthSatisfied(struct filamentconstraintstruct *work);
int filLengthFreeze(simptr sim,struct filamentconstraintstruct *work,const double *diagonal);
int filLengthTangent(simptr sim,struct filamentconstraintstruct *work,const double *in,double *out);
int filLengthPrecondition(simptr sim,struct filamentconstraintstruct *work,struct filamentprecondstruct *band,const double *in,double *out);
void filLengthFree(struct filamentconstraintstruct *work);
void filLengthReport(simptr sim,struct filamentconstraintstruct *work);
int filStericPrepareMovement(simptr sim);
int filStericWorkers(simptr sim);
int filWorkWorkers(simptr sim,int items,int grain);
void filWorkSchedule(simptr sim,int workers);
unsigned char *filChemWork(simptr sim,int count);
/* Each root owns its sum. Member lists are built once per topology change;
   their order matches the old serial scatter exactly, even for nested branches. */
static inline void filStericNodeForce(simptr sim,int i,int implicit) {
 struct filamentstericstruct *w=sim->filss->steric;
 FilStericNode *root=&w->nodes[i];int j,d;
 for(d=0;d<sim->dim;d++) root->force[d]=0;
 if(root->parent!=i) return;
 for(j=w->memberfirst[i];j>=0;j=w->membernext[j]) {
  FilStericNode *node=&w->nodes[j];filamentptr fil=node->fil;
  if(fil->filtype->dynamics!=FDnone && (implicit || fil->filtype->mobility*filNodeMobility(fil,node->node)>0))
   for(d=0;d<sim->dim;d++) root->force[d]+=fil->filwork->forces[node->node][d];
 }
}
void filStericOrdinaryForces(simptr sim,int workers,int freshnoise);
int filStericEnabled(const simptr sim);
int filStericValidate(const simptr sim);
void filStericFree(filamentssptr filss);
int filStericPrepare(simptr sim);
int filStericForces(simptr sim);
int filStericDynamics(simptr sim);
int filStericSegmentBlocked(simptr sim,segmentptr segment);
int filStericRegisterSegment(simptr sim,segmentptr segment);
segmentptr filStericQuery(simptr sim,const double *a,const double *b,double radius,segmentptr trial,double *distance,segmentptr *nearest);
int filStericChemistry(simptr sim,int begin);
void filStericReport(simptr sim);
double filStericGeometry(segmentptr a,segmentptr b,double *s,double *t,double *normal);
void filStericTrimBounds(segmentptr daughter,segmentptr mother,double *lo,double *hi);
void filStericTrimDerivative(segmentptr daughter,segmentptr mother,const double *direction,double *dlo,double *dhi);
double filStericTrim(segmentptr daughter,segmentptr mother);
int filStericExcluded(segmentptr a,segmentptr b);

#endif
