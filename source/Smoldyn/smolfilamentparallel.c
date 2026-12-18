/* Optional scheduling around upstream end-state chemistry. RNG and segment
   births retain their upstream serial order; private bank/state writes scale. */
#include <math.h>
#include <limits.h>
#include <stdlib.h>
#include <float.h>
#include <stdint.h>
#include "smoldyn.h"
#include "smoldynfuncs.h"
#include "smolfilamentsteric.h"
#include "random2.h"

/* Keep the upstream SFMT stream, rejection decisions and saved Gaussian in
   native filament/node/roll order. Expensive Box-Muller transforms and thermal
   amplitude/scatter use workers; no worker ever touches the global generator.
   One cached buffer is reused. Allocation failure falls back before any draws. */
void filPrepareNetworkThermal(simptr sim,int workers,int freshnoise) {
 struct filamentstericstruct *w=sim->filss->steric;
 int f,count=0,first=0,dim=sim->dim,overflow=0;
 double *buffer;
#ifndef _OPENMP
 workers=1;(void)first;
#endif
 for(f=0;f<w->nfilament;f++) {
  FilStericFilament *record=&w->filaments[f];filamentptr fil=record->fil;
  record->thermaloffset=-1;
  if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
  if(freshnoise) fil->filwork->thermtime=-DBL_MAX;
  if(workers>1 && fil->filtype->brownian && sim->time>fil->filwork->thermtime) {
   size_t needed=(size_t)dim*((size_t)fil->nseg+1)+(dim==3?(size_t)fil->nseg:0);
   if(needed>(size_t)(INT_MAX-count)) {overflow=1;break;}
   record->thermaloffset=count;count+=(int)needed;
  }
 }
 if((size_t)count>SIZE_MAX/sizeof(double)) overflow=1;
 if(workers>1 && !overflow && count>w->maxthermal) {
  buffer=(double*)realloc(w->thermal,(size_t)count*sizeof(double));
  if(!buffer) overflow=1;else {w->thermal=buffer;w->maxthermal=count;}
 }
 if(workers<=1 || overflow) {
  for(f=0;f<w->nfilament;f++) {
   filamentptr fil=w->filaments[f].fil;
   if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
   if(freshnoise) fil->filwork->thermtime=-DBL_MAX;
   filSetThermalForces(fil,NULL);
  }
  w->thermalworkers=1;return;
 }
 first=gaussrandDPrepare(w->thermal,count);
 filWorkSchedule(sim,workers);
#ifdef _OPENMP
#pragma omp parallel num_threads(workers)
 {
  /* Canonical pair index remains valid when an incoming cached draw makes
     first odd, or the final draw needs to remain in the global saved cache. */
#pragma omp for schedule(static)
  for(int pair=0;pair<(count-first)/2;pair++)
   gaussrandDTransform(w->thermal,first+2*pair,first+2*pair+2);
#pragma omp for schedule(static,1)
  for(int slot=0;slot<workers;slot++) for(int next=w->workfirst[slot];next>=0;next=w->filaments[next].worknext) {
   FilStericFilament *record=&w->filaments[next];filamentptr fil=record->fil;
   if(!fil->nseg || fil->filtype->dynamics==FDnone) continue;
   if(record->thermaloffset>=0) filSetThermalForces(fil,w->thermal+record->thermaloffset);
   else if(!fil->filtype->brownian) filSetThermalForces(fil,NULL);
  }
 }
#endif
 w->thermalworkers=count?workers:1;if(count) w->thermalbatches++;
}

int filParallelEndTransitions(simptr sim,filamenttypeptr type) {
 int workers=filWorkWorkers(sim,type->nfil,16384),f,e,s,t,any=0;
 double total[2][FESMAX],prob[2][FESMAX];int count[2][FESMAX],single[2][FESMAX];
 unsigned char *next;
 if(workers<=1 || type->nfil>INT_MAX/2) return 0;
 for(e=0;e<2;e++) for(s=0;s<FESMAX;s++) {
  total[e][s]=0;count[e][s]=0;single[e][s]=s;
  for(t=0;t<FESMAX;t++) if(type->endtrans[e][s][t]>0) {
   total[e][s]+=type->endtrans[e][s][t];count[e][s]++;single[e][s]=t;
  }
  prob[e][s]=1-exp(-total[e][s]*sim->dt);any|=count[e][s]>0;
 }
 if(!any) return 1;
 next=filChemWork(sim,2*type->nfil);if(!next) return 0;
 for(f=0;f<type->nfil;f++) for(e=0;e<2;e++) {
  filamentptr fil=type->fillist[f];int state=fil->endstate[e],dest=state;
  if(fil->nseg && count[e][state] && coinrandD(prob[e][state])) {
   dest=single[e][state];
   if(count[e][state]>1) {
    double r=unirandCOD(0,total[e][state]);
    for(t=0;t<FESMAX;t++) if(type->endtrans[e][state][t]>0) {dest=t;r-=type->endtrans[e][state][t];if(r<0) break;}
   }
  }
  next[2*f+e]=(unsigned char)dest;
 }
#ifdef _OPENMP
#pragma omp parallel for num_threads(workers) schedule(static)
#endif
 for(f=0;f<type->nfil;f++) for(int end=0;end<2;end++) type->fillist[f]->endstate[end]=(enum FilEndState)next[2*f+end];
 return 1;
}

int filParallelEndDynamics(simptr sim,filamenttypeptr type) {
 int workers=filWorkWorkers(sim,type->nfil,2048),f,e,s,active[2]={0,0},end;
 unsigned char *ready;
 if(workers<=1 || type->elongmodel || type->stdlen<=0) return 0;
 /* Two growing ends can compete for one length ceiling; retain the generic
    upstream loop for that case, shrinking and force-dependent barbed kinetics. */
 for(e=0;e<2;e++) for(s=0;s<FESMAX;s++) {
  if(type->endrate[e][s]<0 || (s==FESbarbed && (type->barbedparameters[e][0]>0 || type->barbedparameters[e][1]>0))) return 0;
  active[e]|=type->endrate[e][s]>0;
 }
 if(active[0] && active[1]) return 0;
 if(!active[0] && !active[1]) return 1;
 end=active[1]?1:0;if(workers>4) workers=4;
 ready=filChemWork(sim,type->nfil);if(!ready) return 0;
#ifdef _OPENMP
#pragma omp parallel for num_threads(workers) schedule(static)
#endif
 for(f=0;f<type->nfil;f++) {
  filamentptr fil=type->fillist[f];double length=type->endrate[end][fil->endstate[end]]*sim->dt;
  ready[f]=0;
  if(!fil->nseg || length<=0 || (type->elongmaxlen>0 && filContourLength(fil)>=type->elongmaxlen)) continue;
  if(fil->lenbank[end]+length<type->stdlen) fil->lenbank[end]+=length;else ready[f]=1;
 }
 for(f=0;f<type->nfil;f++) if(ready[f]) {
  filamentptr fil=type->fillist[f];
  filEndLengthChange(sim,fil,end,type->endrate[end][fil->endstate[end]]*sim->dt);
 }
 return 1;
}
