/* Native-stream and worker reproducibility oracles for thermal preparation. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "smoldyn.h"
#include "smoldynfuncs.h"
#include "smolfilamentsteric.h"
#include "random2.h"
#ifdef _OPENMP
#include <omp.h>
#endif
#ifdef SMOLDYN_PROFILE
#include "smolprofile.h"
#endif
#undef CHECK
#define CHECK(c) do {if(!(c)) {fprintf(stderr,"FAIL Brownian line %d: %s\n",__LINE__,#c);exit(1);}} while(0)
filamenttypeptr filAddFilamentType(simptr sim,const char *name);
int filAddSegment(filamentptr fil,const double *pos,double length,const double *angle,double thick,char end);
filamentworkptr filWorkAlloc(filamentptr fil,int maxseg);

static void gaussian_stream(void) {
 int count,odd,i,first;double expected[257],actual[257],tail[17];
 for(odd=0;odd<2;odd++) for(count=0;count<=257;count++) {
  randomize(51);if(odd) gaussrandD();
  for(i=0;i<count;i++) expected[i]=gaussrandD();
  for(i=0;i<17;i++) tail[i]=gaussrandD();
  randomize(51);if(odd) gaussrandD();first=gaussrandDPrepare(actual,count);
#ifdef _OPENMP
#pragma omp parallel for num_threads(4) schedule(static)
#endif
  for(i=0;i<(count-first)/2;i++) gaussrandDTransform(actual,first+2*i,first+2*i+2);
  CHECK(!memcmp(actual,expected,(size_t)count*sizeof(double)));
  for(i=0;i<17;i++) CHECK(tail[i]==gaussrandD());
 }
 puts("PASS odd/even batches and incoming Gaussian caches match scalar values and subsequent RNG exactly");
}

static simptr scene(int dim,int filaments,int segments) {
 simptr sim=simalloc("");filamenttypeptr t;int f,j,d;char line[64];
 CHECK(sim);CHECK(!simsetdim(sim,dim));Simsetrandseed(sim,13);sim->dt=1e-4;
 for(d=0;d<dim;d++) {sprintf(line,"%c -100 100 r","xyz"[d]);CHECK(!simreadstring(sim,NULL,"boundaries",line));}
 t=filAddFilamentType(sim,"actin");CHECK(t);t->stdlen=0.01;t->dynamics=FDimplicitnetwork;
 t->kT=0.001;t->brownian=1;t->klen=0;t->kypr[0]=t->kypr[1]=t->kypr[2]=0;
 t->implicittol=1e-12;t->implicititerations=30;t->implicitkrylov=100;
 for(f=0;f<filaments;f++) {
  filamentptr fil=filAddFilament(t,NULL);double pos[3]={0,f*0.02,0},angle[3]={0,0,0};CHECK(fil);
  for(j=0;j<segments;j++) CHECK(!filAddSegment(fil,j?NULL:pos,0.01,angle,1,'p'));
  CHECK(filWorkAlloc(fil,fil->maxseg));
 }
 CHECK(!filStericPrepare(sim));CHECK(!filStericPrepareMovement(sim));return sim;
}

static int cache(simptr sim,double *values) {
 int f,j,d,n=0;
 for(f=0;f<sim->filss->steric->nfilament;f++) {
  filamentptr fil=sim->filss->steric->filaments[f].fil;
  if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
  for(j=0;j<=fil->nseg;j++) for(d=0;d<sim->dim;d++) values[n++]=fil->filwork->thermforce[j][d];
  if(sim->dim==3) for(j=0;j<fil->nseg;j++) values[n++]=fil->filwork->thermtorque[j];
 }
 return n;
}

static void thermal_cache(void) {
 int dim,odd,pass,f,j,n,m;double expected[20000],actual[20000],tail[17];
 for(dim=2;dim<=3;dim++) {
  simptr sim=scene(dim,12,5);filamenttypeptr off=filAddFilamentType(sim,"off"),cold=filAddFilamentType(sim,"cold");
  off->dynamics=cold->dynamics=FDimplicitnetwork;off->brownian=0;cold->kT=0;
  for(f=0;f<2;f++) {filamentptr fil=filAddFilament(f?cold:off,NULL);double pos[3]={0,2+f,0},angle[3]={0};
   CHECK(fil);CHECK(!filAddSegment(fil,pos,0.01,angle,1,'p'));CHECK(filWorkAlloc(fil,fil->maxseg));}
  CHECK(filAddFilament(off,NULL));
  for(f=0;f<12;f++) for(j=0;j<=5;j++) sim->filss->filtypes[0]->fillist[f]->nodemobility[j]=j==2?0:0.5+0.1*j;
  for(pass=0;pass<3;pass++) {
   if(pass) {double angle[3]={0.1,0.1,0};filamentptr fil=sim->filss->filtypes[0]->fillist[0];CHECK(!filAddSegment(fil,NULL,0.01,angle,1,'p'));CHECK(filWorkAlloc(fil,fil->maxseg));}
   CHECK(!filStericPrepareMovement(sim));sim->time+=sim->dt;
   for(odd=0;odd<2;odd++) {
    Simsetrandseed(sim,71);if(odd) gaussrandD();filPrepareNetworkThermal(sim,1,1);n=cache(sim,expected);
    for(j=0;j<17;j++) tail[j]=gaussrandD();
    Simsetrandseed(sim,71);if(odd) gaussrandD();filPrepareNetworkThermal(sim,4,1);m=cache(sim,actual);
    CHECK(n==m && !memcmp(expected,actual,(size_t)n*sizeof(double)));
    filPrepareNetworkThermal(sim,4,0); /* Repeated residuals draw no new noise. */
    for(j=0;j<17;j++) CHECK(tail[j]==gaussrandD());
   }
  }
  simfree(sim);
 }
 puts("PASS native/parallel forces and rolls, 2D/3D, zero/uneven mobility, Brownian off, zero kT, empty slots, growth and cache reuse");
}

static void dynamics(void) {
 simptr a=scene(3,24,48),b=scene(3,24,48);int f,j;
 CHECK(!filSetWorkers(a,1));CHECK(!filSetWorkers(b,filWorkersSupported()?4:1));
 Simsetrandseed(a,101);CHECK(!filDynamics(a));Simsetrandseed(b,101);CHECK(!filDynamics(b));
 if(filWorkersSupported()) CHECK(b->filss->steric->thermalbatches && b->filss->steric->thermalworkers==4);
 for(f=0;f<24;f++) {
  filamentptr fa=a->filss->filtypes[0]->fillist[f],fb=b->filss->filtypes[0]->fillist[f];
  for(j=0;j<=48;j++) CHECK(!memcmp(fa->nodes[j],fb->nodes[j],3*sizeof(double)));
  for(j=0;j<48;j++) CHECK(!memcmp(fa->segments[j]->qabs,fb->segments[j]->qabs,4*sizeof(double)));
 }
 simfree(a);simfree(b);puts("PASS bitwise-identical thermal dynamics and material frames with 1/4 workers");
}

#ifdef SMOLDYN_PROFILE
static void benchmark(void) {
 simptr sim=scene(3,1024,32);int workers,repeat,i;double start;
 puts("workers,repeat,thermal_seconds");
 for(repeat=0;repeat<3;repeat++) for(workers=1;workers<=8;workers*=2) {
  if(!filWorkersSupported() && workers>1) continue;
  for(i=0;i<5;i++) filPrepareNetworkThermal(sim,workers,1);
  start=smolProfileClock();for(i=0;i<100;i++) filPrepareNetworkThermal(sim,workers,1);
  printf("%d,%d,%.9f\n",workers,repeat+1,smolProfileClock()-start);fflush(stdout);
 }
 simfree(sim);
}
#endif
int main(int argc,char **argv) {
 setvbuf(stdout,NULL,_IONBF,0);
#ifdef SMOLDYN_PROFILE
 if(argc>1 && !strcmp(argv[1],"--benchmark")) {benchmark();return 0;}
#else
 (void)argc;(void)argv;
#endif
 gaussian_stream();thermal_cache();dynamics();puts("All Brownian worker checks passed.");return 0;
}
