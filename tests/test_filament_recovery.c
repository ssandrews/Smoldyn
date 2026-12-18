/* Stochastic and mechanical oracles for bounded coupled-solver recovery. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "smoldyn.h"
#include "smoldynfuncs.h"
#include "smolfilamentsteric.h"
#include "random2.h"
#undef CHECK
#define CHECK(c) do {if(!(c)) {fprintf(stderr,"FAIL recovery line %d: %s\n",__LINE__,#c);exit(1);}} while(0)
#define NEAR(a,b,t) CHECK(fabs((a)-(b))<(t))
filamenttypeptr filAddFilamentType(simptr sim,const char *name);
filamenttypeptr filtypeReadString(simptr sim,ParseFilePtr pfp,filamenttypeptr type,const char *word,char *line);
filamentworkptr filWorkAlloc(filamentptr fil,int maxseg);
int filAddSegment(filamentptr fil,const double *pos,double length,const double *angle,double thick,char end);
void filNodes2Angles(filamentptr fil,int lo,int hi);
void filComputeForces(filamentptr fil,int lo,int hi);
filamentptr filAddBranch(simptr sim,filamentptr mother,int node,char end,double length,const double *angle,double thick,const char *name);
void filRemoveJunction(filjunctionptr joint);

static simptr scene(int dim) {
 simptr sim=simalloc("");char line[64];CHECK(sim);CHECK(!simsetdim(sim,dim));Simsetrandseed(sim,41);sim->dt=1e-4;
 for(int d=0;d<dim;d++) {sprintf(line,"%c -2 2 r","xyz"[d]);CHECK(!simreadstring(sim,NULL,"boundaries",line));}
 return sim;
}
static filamenttypeptr type(simptr sim) {
 filamenttypeptr t=filAddFilamentType(sim,"actin");CHECK(t);t->dynamics=FDimplicitnetwork;t->stdlen=0.01;t->klen=10000;
 t->kypr[0]=t->kypr[1]=t->kypr[2]=0;t->kT=0;t->brownian=0;t->mobility=1;
 t->implicititerations=40;t->implicitkrylov=100;t->implicittol=1e-8;return t;
}
static filamentptr chain(filamenttypeptr t,int n) {
 filamentptr f=filAddFilament(t,NULL);double x[3]={0},a[3]={0};CHECK(f);
 for(int j=0;j<n;j++) CHECK(!filAddSegment(f,j?NULL:x,.01,a,1,'p'));
 CHECK(filWorkAlloc(f,f->maxseg));return f;
}
static void prepare(simptr sim) {CHECK(!filStericPrepare(sim));CHECK(!filStericPrepareMovement(sim));}

static void bridge_variance(void) {
 for(int dim=2;dim<=3;dim++) {
  simptr sim=scene(dim);filamenttypeptr t=type(sim);filamentptr f=chain(t,1);double right[8],left[8],parent[8],tail[17];
  double sl=0,sr=0,sll=0,srr=0,slr=0,h=sim->dt;int samples=12000;
  t->brownian=1;t->kT=.001;f->nodemobility[0]=.3;f->nodemobility[1]=1.7;prepare(sim);
  for(int k=0;k<samples;k++) {
   filPrepareNetworkThermal(sim,1,1);
   for(int j=0;j<2;j++) for(int d=0;d<3;d++) parent[4*j+d]=f->filwork->thermforce[j][d];
   parent[3]=f->filwork->thermtorque[0];
   filImplicitSplitNoise(sim,1,right);
   for(int j=0;j<2;j++) for(int d=0;d<dim;d++) {
    double a=h*.5*f->nodemobility[j]*f->filwork->thermforce[j][d],b=h*.5*f->nodemobility[j]*right[4*j+d];
    NEAR(a+b,h*f->nodemobility[j]*parent[4*j+d],2e-18);
   }
   if(dim==3) NEAR(h*.5*(f->filwork->thermtorque[0]+right[3]),h*parent[3],2e-18);
   {double a=h*.5*f->nodemobility[0]*f->filwork->thermforce[0][0],b=h*.5*f->nodemobility[0]*right[0];sl+=a;sr+=b;sll+=a*a;srr+=b*b;slr+=a*b;}
  }
  {double expected=t->kT*f->nodemobility[0]*h,vl=sll/samples-sl*sl/(samples*samples),vr=srr/samples-sr*sr/(samples*samples),cov=slr/samples-sl*sr/(samples*samples);
   CHECK(fabs(vl/expected-1)<.06 && fabs(vr/expected-1)<.06 && fabs(cov/expected)<.06);}
  for(int run=0;run<2;run++) {
   Simsetrandseed(sim,17);gaussrandD();filPrepareNetworkThermal(sim,1,1);filImplicitSplitNoise(sim,run && filWorkersSupported()?4:1,right);
   if(!run) {for(int j=0;j<2;j++) for(int d=0;d<3;d++) left[4*j+d]=f->filwork->thermforce[j][d];left[3]=f->filwork->thermtorque[0];memcpy(parent,right,sizeof(parent));for(int i=0;i<17;i++) tail[i]=gaussrandD();}
   else {for(int j=0;j<2;j++) for(int d=0;d<dim;d++) CHECK(left[4*j+d]==f->filwork->thermforce[j][d]);CHECK(!memcmp(parent,right,7*sizeof(double)));for(int i=0;i<17;i++) CHECK(tail[i]==gaussrandD());}
  }
  simfree(sim);
 }
 puts("PASS Brownian bridge conserved translation/roll increments, correct half variances, independent children and exact worker/RNG reproducibility");
}

static void bounded_rollback(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr f=chain(t,1);double saved[2][3],tail[17];
 unsigned long long splits,rejected;int depth;
 t->klen=-1;t->brownian=1;t->kT=.001;t->implicitbisections=2;t->endrate[1][FESopen]=.15;
 f->nodes[1][0]=.012;f->nodemobility[0]=f->nodemobility[1]=0;filNodes2Angles(f,-1,-1);
 memcpy(saved[0],f->nodes[0],sizeof(saved[0]));memcpy(saved[1],f->nodes[1],sizeof(saved[1]));
 Simsetrandseed(sim,81);for(int i=0;i<21;i++) gaussrandD();for(int i=0;i<17;i++) tail[i]=gaussrandD();
 Simsetrandseed(sim,81);CHECK(filDynamics(sim));
 CHECK(!memcmp(saved[0],f->nodes[0],sizeof(saved[0])) && !memcmp(saved[1],f->nodes[1],sizeof(saved[1])));
 NEAR(sim->dt,1e-4,1e-18);NEAR(f->lenbank[1],.15*sim->dt,1e-18);
 filImplicitRecoveryStats(sim,NULL,&splits,&rejected,&depth);CHECK(splits==2 && rejected==3 && depth==2);
 for(int i=0;i<17;i++) CHECK(tail[i]==gaussrandD());
 simfree(sim);puts("PASS bounded failure, exact outer rollback, retained chemistry once, restored dt and no rejected-increment redraws");
}

static void failure_capture(void) {
 const char *name="test_filament_failure.txt";
 char input[64],line[1024];double position[2][3],tail[8];int saw_failure=0,saw_end=0,saw_attempt=0;
 remove(name);
 for(int run=0;run<2;run++) {
  simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr f=chain(t,1);
  CHECK(!sim->filss->failurefile[0]);
  if(run) {
   strcpy(input,name);CHECK(!simreadstring(sim,NULL,"filament_failure_file",input));
   strcpy(input,"bad.txt extra");CHECK(simreadstring(sim,NULL,"filament_failure_file",input));
   CHECK(!strcmp(sim->filss->failurefile,name));
  }
  t->klen=-1;t->brownian=1;t->kT=.001;t->implicitbisections=2;
  f->nodes[1][0]=.012;f->nodemobility[0]=f->nodemobility[1]=0;filNodes2Angles(f,-1,-1);
  Simsetrandseed(sim,81);CHECK(filDynamics(sim));
  for(int j=0;j<2;j++) {
   if(!run) memcpy(position[j],f->nodes[j],sizeof(position[j]));
   else CHECK(!memcmp(position[j],f->nodes[j],sizeof(position[j])));
  }
  for(int j=0;j<8;j++) {
   double value=gaussrandD();if(!run) tail[j]=value;else CHECK(value==tail[j]);
  }
  FILE *out=fopen(name,"r");
  if(!run) CHECK(!out);
  else {
   CHECK(out);
   while(fgets(line,sizeof(line),out)) {
    if(!strncmp(line,"FAILURE ",8)) {CHECK(strstr(line,"depth 2"));saw_failure++;}
    if(!strncmp(line,"ATTEMPT ",8)) saw_attempt++;
    if(!strncmp(line,"END_SMOLDYN_FILAMENT_FAILURE",27)) saw_end++;
   }
   fclose(out);
  }
  simfree(sim);
 }
 CHECK(saw_failure==1 && saw_end==1 && saw_attempt==3);
 CHECK(!remove(name));
 puts("PASS terminal diagnostic, optional parser, unchanged rollback and Brownian RNG");
}

static void adaptive_motion(void) {
 int found=0;
 for(int k=0;k<5 && !found;k++) {
  double h=1e-4*pow(3,k);int basefailed=0;
  for(int repair=0;repair<2;repair++) {
   simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr f=chain(t,4);double center[3]={0};
   unsigned long long splits;int er;
   sim->dt=h;t->kypr[0]=t->kypr[1]=.01;t->implicititerations=1;t->implicitpreconditioner=1;t->implicitrecovery=repair;t->implicitbisections=6;
   f->nodes[2][1]=.004;filNodes2Angles(f,-1,-1);
   for(int j=0;j<=4;j++) for(int d=0;d<3;d++) center[d]+=f->nodes[j][d]/5;
   er=filDynamics(sim);filImplicitRecoveryStats(sim,NULL,&splits,NULL,NULL);
   if(!repair) basefailed=er;
   else if(basefailed && !er && splits) {
    for(int d=0;d<3;d++) {double got=0;for(int j=0;j<=4;j++) got+=f->nodes[j][d]/5;NEAR(got,center[d],3e-8);}
    found=1;printf("PASS actual nonlinear recovery with h=%g, %llu bridge subdivisions, center of mass conserved\n",h,splits);
   }
   simfree(sim);
  }
 }
 CHECK(found);
}

static void parser(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim);char s[32];CHECK(t->implicitrecovery==1 && t->implicitbisections==4);
 CHECK(t->implicitdetachfraction==0 && t->implicitdetachlimit==1);
 strcpy(s,"0.95");CHECK(filtypeReadString(sim,NULL,t,"implicit_junction_detach_fraction",s));NEAR(t->implicitdetachfraction,.95,1e-15);
 strcpy(s,"0.5");CHECK(!filtypeReadString(sim,NULL,t,"implicit_junction_detach_fraction",s));NEAR(t->implicitdetachfraction,.95,1e-15);
 strcpy(s,"nan");CHECK(!filtypeReadString(sim,NULL,t,"implicit_junction_detach_fraction",s));NEAR(t->implicitdetachfraction,.95,1e-15);
 strcpy(s,"0 extra");CHECK(!filtypeReadString(sim,NULL,t,"implicit_junction_detach_fraction",s));NEAR(t->implicitdetachfraction,.95,1e-15);
 strcpy(s,"0");CHECK(filtypeReadString(sim,NULL,t,"implicit_junction_detach_fraction",s));CHECK(t->implicitdetachfraction==0);
 strcpy(s,"16");CHECK(filtypeReadString(sim,NULL,t,"implicit_junction_detach_limit",s));CHECK(t->implicitdetachlimit==16);
 strcpy(s,"0");CHECK(!filtypeReadString(sim,NULL,t,"implicit_junction_detach_limit",s));CHECK(t->implicitdetachlimit==16);
 strcpy(s,"17");CHECK(!filtypeReadString(sim,NULL,t,"implicit_junction_detach_limit",s));CHECK(t->implicitdetachlimit==16);
 strcpy(s,"0");CHECK(filtypeReadString(sim,NULL,t,"implicit_recovery",s));CHECK(!t->implicitrecovery);
 strcpy(s,"2");CHECK(!filtypeReadString(sim,NULL,t,"implicit_recovery",s));CHECK(!t->implicitrecovery);
 strcpy(s,"8");CHECK(filtypeReadString(sim,NULL,t,"implicit_max_bisections",s));CHECK(t->implicitbisections==8);
 strcpy(s,"9");CHECK(!filtypeReadString(sim,NULL,t,"implicit_max_bisections",s));CHECK(t->implicitbisections==8);
 strcpy(s,"4 extra");CHECK(!filtypeReadString(sim,NULL,t,"implicit_max_bisections",s));CHECK(t->implicitbisections==8);
 simfree(sim);puts("PASS recovery defaults, limits and atomic parser rejection");
}
static void dominant_junction(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr m=chain(t,3);
 double angle[3]={1.344,0,0},share;filamentptr d=filAddBranch(sim,m,1,'m',.01,angle,1,"daughter");CHECK(d);
 prepare(sim);int n=sim->filss->steric->nnode;double *r=calloc(4*n,sizeof(double));CHECK(r);
 int near=sim->filss->steric->nodes[d->stericnodeoffset].parent,far=d->stericnodeoffset+1;
 r[3*near]=.0005;r[3*far]=.001;
 CHECK(!filImplicitDominantJunction(sim,r,1e-6,&share));
 t->implicitdetachfraction=.95;CHECK(filImplicitDominantJunction(sim,r,1e-6,&share)==d->endjunct[0]);NEAR(share,1,1e-15);
 r[3*(m->stericnodeoffset+3)]=.001;CHECK(!filImplicitDominantJunction(sim,r,1e-6,&share));
 r[3*(m->stericnodeoffset+3)]=0;r[3*far]=0;CHECK(!filImplicitDominantJunction(sim,r,1e-6,&share));
 r[3*far]=1e-7;r[3*near]=1e-7;CHECK(!filImplicitDominantJunction(sim,r,1e-6,&share));
 r[3*far]=NAN;CHECK(!filImplicitDominantJunction(sim,r,1e-6,&share));
 free(r);simfree(sim);puts("PASS junction selection: shared-root accounting, disabled default, dominance, absolute tolerance, unrelated-node error and nonfinite rejection");
}

/* Deliberately under-budget Newton on a single misoriented azimuth spring.
   Removing that spring/attachment leaves two force-free filaments, providing
   an independent exact oracle for the successful last-resort transaction. */
static simptr detach_scene(void) {
 simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr m=chain(t,3);
 double angle[3]={1.344,0,0};filamentptr d=filAddBranch(sim,m,1,'m',.01,angle,1,"daughter");CHECK(d);
 t->klen=0;t->branchforceazimuth=.76;t->implicititerations=1;t->implicitrecovery=0;t->implicittol=1e-10;
 double dy=d->nodes[1][1]-d->nodes[0][1],dz=d->nodes[1][2]-d->nodes[0][2];
 d->nodes[1][1]=d->nodes[0][1]+cos(.7)*dy-sin(.7)*dz;
 d->nodes[1][2]=d->nodes[0][2]+sin(.7)*dy+cos(.7)*dz;filNodes2Angles(d,-1,-1);
 strcpy(sim->filss->failurefile,"test_junction_detach_failure.txt");return sim;
}
static void automatic_detachment(void) {
 const char *log="test_junction_detach_failure.txt.detachments.log";remove(log);remove("test_junction_detach_failure.txt");
 for(int enabled=0;enabled<4;enabled++) {
  simptr sim=detach_scene();filamenttypeptr t=sim->filss->filtypes[0];filamentptr m=t->fillist[0],d=t->fillist[1];
  double saved[3];memcpy(saved,d->nodes[1],sizeof(saved));int segments=m->nseg+d->nseg;
  if(enabled) t->implicitdetachfraction=.95;
  if(enabled==2) t->klen=-1;
  /* Tiny contact stiffness makes the accepted displacement negligible while
     still requiring newly exposed attachment contacts to enter the pair list. */
  if(enabled==3) {t->stericradius=.0035;t->stericskin=.002;t->sterick=1e-6;}
  int er=filDynamics(sim);
  CHECK(enabled?!er:er);CHECK(t->nfil==2 && m->nseg+d->nseg==segments);
  for(int k=0;k<3;k++) NEAR(saved[k],d->nodes[1][k],1e-15);
  if(enabled) {CHECK(sim->filss->njunct==0 && !d->endjunct[0]);CHECK(sim->filss->steric->nodes[d->stericnodeoffset].parent==d->stericnodeoffset);}
  else CHECK(sim->filss->njunct==1 && d->endjunct[0]);
  if(enabled==3) CHECK(sim->filss->steric->contacts>0);
  simfree(sim);
 }
 FILE *out=fopen(log,"r");CHECK(out);char line[2048];int attempts=0,commits=0;
 while(fgets(line,sizeof(line),out)) {if(strstr(line,"JUNCTION_DETACH ATTEMPT")) attempts++;if(strstr(line,"JUNCTION_DETACH COMMIT")) commits++;CHECK(!strstr(line,"ROLLBACK"));}
 fclose(out);CHECK(attempts==3 && commits==3);CHECK(!remove(log));CHECK(!remove("test_junction_detach_failure.txt"));
 puts("PASS elastic/fixed/contact failures rescue by detachment, preserve material, rebuild roots/contact exclusions and persist ATTEMPT/COMMIT");
}
static void detachment_budget(void) {
 const char *log="test_junction_detach_failure.txt.detachments.log";
 for(int budget=1;budget<=2;budget++) {
  remove(log);remove("test_junction_detach_failure.txt");
  simptr sim=detach_scene();filamenttypeptr t=sim->filss->filtypes[0];filamentptr m=t->fillist[0];
  double angle[3]={1.344,0,0};filamentptr other=filAddBranch(sim,m,2,'m',.01,angle,1,"second");CHECK(other);
  double y=other->nodes[1][1]-other->nodes[0][1],z=other->nodes[1][2]-other->nodes[0][2];
  other->nodes[1][1]=other->nodes[0][1]+cos(.01)*y-sin(.01)*z;
  other->nodes[1][2]=other->nodes[0][2]+sin(.01)*y+cos(.01)*z;filNodes2Angles(other,-1,-1);
  t->implicitdetachfraction=.95;t->implicitdetachlimit=budget;
  int er=filDynamics(sim);CHECK(budget==1?er:!er);CHECK(sim->filss->njunct==(budget==1?2:0));CHECK(t->nfil==3);
  FILE *out=fopen(log,"r");CHECK(out);char line[2048];int attempts=0,commits=0,rollbacks=0;
  while(fgets(line,sizeof(line),out)) {attempts+=strstr(line,"JUNCTION_DETACH ATTEMPT")!=NULL;commits+=strstr(line,"JUNCTION_DETACH COMMIT")!=NULL;rollbacks+=strstr(line,"JUNCTION_DETACH ROLLBACK")!=NULL;}
  fclose(out);CHECK(attempts==budget && commits==(budget==1?0:2) && rollbacks==(budget==1?1:0));
  simfree(sim);CHECK(!remove(log));CHECK(!remove("test_junction_detach_failure.txt"));
 }
 puts("PASS intervention budget bounds retries; one intervention rolls back while two release two independent dominant junctions");
}
static void detachment_rollback(void) {
 const char *log="test_junction_detach_failure.txt.detachments.log";remove(log);remove("test_junction_detach_failure.txt");
 simptr sim=detach_scene();filamenttypeptr t=sim->filss->filtypes[0];filamentptr m=t->fillist[0],d=t->fillist[1];
 t->implicitdetachfraction=.95;t->kypr[0]=t->kypr[1]=.0001;
 double angle[3]={1.344,0,0};CHECK(filAddBranch(sim,m,2,'m',.01,angle,1,"other"));
 filamentptr f=chain(t,3);f->nodes[2][1]=.003;filNodes2Angles(f,-1,-1);
 filjunctionptr first=sim->filss->junctlist[0],second=sim->filss->junctlist[1];struct filjunctionstruct saved=*first;
 double positions[32][3];int n=0;
 for(int k=0;k<t->nfil;k++) for(int j=0;j<=t->fillist[k]->nseg;j++) memcpy(positions[n++],t->fillist[k]->nodes[j],3*sizeof(double));
 CHECK(filDynamics(sim));CHECK(sim->filss->njunct==2 && d->endjunct[0]==first);
 CHECK(sim->filss->junctlist[0]==first && sim->filss->junctlist[1]==second);
 CHECK(m->juncts[0]==first && m->juncts[1]==second);
 CHECK(first->fil==saved.fil && first->target==saved.target && first->end==saved.end && first->node==saved.node && first->rigid==saved.rigid && first->bend==saved.bend && first->azim0==saved.azim0);
 n=0;for(int k=0;k<t->nfil;k++) for(int j=0;j<=t->fillist[k]->nseg;j++) CHECK(!memcmp(positions[n++],t->fillist[k]->nodes[j],3*sizeof(double)));
 FILE *out=fopen(log,"r");CHECK(out);char line[2048];int attempts=0,rollbacks=0;
 while(fgets(line,sizeof(line),out)) {if(strstr(line,"JUNCTION_DETACH ATTEMPT")) attempts++;if(strstr(line,"JUNCTION_DETACH ROLLBACK")) rollbacks++;CHECK(!strstr(line,"COMMIT"));}
 fclose(out);CHECK(attempts==1 && rollbacks==1);simfree(sim);CHECK(!remove(log));CHECK(!remove("test_junction_detach_failure.txt"));
 puts("PASS failed rescue restores original junction identities, both list orders, birth azimuth, all outer coordinates and records ROLLBACK");
}
static void detachment_brownian(void) {
 const char *log="filament_failure.detachments.log";remove(log);
 double positions[8][3],tail[17];
 for(int run=0;run<3;run++) {
  int automatic=run>0,workers=run==2 && filWorkersSupported()?4:1;
  simptr sim=detach_scene();filamenttypeptr t=sim->filss->filtypes[0];
  sim->filss->failurefile[0]=0;
  t->brownian=1;t->kT=.001;t->implicittol=1e-7;
  /* One Newton iteration intentionally leaves some unrelated thermal defect;
     use a lower test threshold to exercise the noise-preserving transaction. */
  if(automatic) t->implicitdetachfraction=.7;else filRemoveJunction(t->fillist[1]->endjunct[0]);
  prepare(sim);sim->filss->steric->workersused=workers;filWorkSchedule(sim,workers);
  Simsetrandseed(sim,87);CHECK(!filImplicitSave(sim,0));CHECK(!filImplicitStep(sim,workers));
  CHECK(!surfforceclampend(sim,1));CHECK(!filImplicitDetachFinish(sim,0));CHECK(sim->filss->njunct==0);
  int n=0;for(int f=0;f<t->nfil;f++) for(int j=0;j<=t->fillist[f]->nseg;j++,n++) {
   if(!automatic) memcpy(positions[n],t->fillist[f]->nodes[j],3*sizeof(double));
   else for(int d=0;d<3;d++) NEAR(positions[n][d],t->fillist[f]->nodes[j][d],1e-13);
  }
  for(int j=0;j<17;j++) {double value=gaussrandD();if(!automatic) tail[j]=value;else CHECK(tail[j]==value);}
  simfree(sim);
 }
 CHECK(!remove(log));
 puts("PASS 1/4-worker Brownian rescue works without failure snapshots, matches detached reference trajectory and preserves exact RNG stream");
}
static void brownian_adaptive_motion(void) {
 simptr sims[2];double tail[17];unsigned long long counts[2];
 for(int run=0;run<2;run++) {
  simptr sim=scene(3);filamenttypeptr t=type(sim);filamentptr f=chain(t,4);
  double center[3]={0},expected[3]={0};int workers=run && filWorkersSupported()?4:1;
  sims[run]=sim;t->brownian=1;t->kT=.001;t->kypr[0]=t->kypr[1]=.01;
  /* Deliberately under-budget Newton to exercise bridging; retain a stricter
     residual than production while checking an independent COM invariant. */
  t->implicittol=1e-7;
  t->implicititerations=1;t->implicitpreconditioner=1;t->implicitbisections=8;
  f->nodes[2][1]=.004;filNodes2Angles(f,-1,-1);prepare(sim);
  for(int j=0;j<=4;j++) for(int d=0;d<3;d++) center[d]+=f->nodes[j][d]/5;
  Simsetrandseed(sim,97);filPrepareNetworkThermal(sim,1,1);
  for(int j=0;j<=4;j++) for(int d=0;d<3;d++) expected[d]+=sim->dt*f->filwork->thermforce[j][d]/5;
  /* Exercise the real four-worker kernels even for this small oracle, where
     the ordinary performance policy would intentionally select one worker. */
  Simsetrandseed(sim,97);sim->filss->steric->workersused=workers;filWorkSchedule(sim,workers);
  CHECK(!filImplicitSave(sim,0));CHECK(!filImplicitStep(sim,workers));CHECK(!surfforceclampend(sim,1));
  filImplicitRecoveryStats(sim,NULL,&counts[run],NULL,NULL);CHECK(counts[run]>0);
  for(int d=0;d<3;d++) {double got=0;for(int j=0;j<=4;j++) got+=f->nodes[j][d]/5;NEAR(got-center[d],expected[d],3e-8);}
  if(!run) for(int j=0;j<17;j++) tail[j]=gaussrandD();else for(int j=0;j<17;j++) CHECK(tail[j]==gaussrandD());
 }
 CHECK(counts[0]==counts[1]);
 for(int j=0;j<=4;j++) CHECK(!memcmp(sims[0]->filss->filtypes[0]->fillist[0]->nodes[j],sims[1]->filss->filtypes[0]->fillist[0]->nodes[j],3*sizeof(double)));
 simfree(sims[0]);simfree(sims[1]);puts("PASS actual adaptive Brownian mechanics preserves parent center-of-mass increment and exact 1/4-worker trajectory/RNG");
}
int main(void) {setvbuf(stdout,NULL,_IONBF,0);parser();dominant_junction();automatic_detachment();detachment_budget();detachment_rollback();detachment_brownian();bridge_variance();bounded_rollback();failure_capture();adaptive_motion();brownian_adaptive_motion();puts("All implicit recovery checks passed.");return 0;}
