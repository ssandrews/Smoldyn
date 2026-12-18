/* Tests the Libsmoldyn getter functions that let a client, such as a graphical
 user interface, read a simulation's state: dimension, times, boundaries,
 graphics settings, species and molecule styles, molecule positions, surface
 styles and panel geometry, molecule counts, output files, mobility and reactions, plus the non-variadic logging callback.

 The test writes its own configuration file, loads it, checks the values it
 reads back against the file, runs part of the simulation, and checks that
 molecule lists stay consistent with smolGetMoleculeCount. It returns 0 if all
 checks pass and 1 otherwise. */

#include <libsmoldyn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int Failures=0;

#define CHECK(cond) do { if(!(cond)) { fprintf(stderr,"FAILED line %d: %s\n",__LINE__,#cond); Failures++; }} while(0)
#define CLOSE(a,b) (fabs((a)-(b))<1e-9)

static const char *ModelText=
	"dim 3\n"
	"boundaries 0 0 10 r\n"
	"boundaries 1 0 10 r\n"
	"boundaries 2 0 10 p\n"
	"species A B\n"
	"difc A 1\n"
	"difc B 1\n"
	"color A 1 0 0\n"
	"color B 0 0 1\n"
	"display_size A 3\n"
	"display_size B 2\n"
	"time_start 0\n"
	"time_stop 1\n"
	"time_step 0.01\n"
	"random_seed 1\n"
	"graphics opengl_good\n"
	"graphic_iter 5\n"
	"background_color 0 0 0\n"
	"frame_thickness 3\n"
	"start_surface membrane\n"
	"action both all reflect\n"
	"color front 0 1 0 0.5\n"
	"color back 1 1 0 1\n"
	"thickness 2\n"
	"polygon front f\n"
	"polygon back e\n"
	"panel sphere 5 5 5 3 20 15 s1\n"
	"panel rect +0 0 0 0 10 10 r1\n"
	"end_surface\n"
	"mol 50 A 5 5 5\n"
	"mol 30 B u u u\n"
	"reaction r1 A -> B 1\n"
	"end_file\n";

struct LogCapture {
	int nmessages;
	int sawuserdata;
	};

static void logcallback(simptr sim,int importance,const char *message,void *userdata) {
	struct LogCapture *capture=(struct LogCapture*)userdata;
	(void)sim;
	(void)importance;
	if(!capture) return;
	capture->sawuserdata=1;
	if(message && message[0]) capture->nmessages++;
	return; }


/* Checks that the molecule list from smolGetMolecules agrees with
 smolGetMoleculeCount, and that the positions are real: every A starts at the
 center of the reflective sphere, so it stays within the sphere's radius.  B
 molecules are only checked for finite positions, because Smoldyn ignores
 boundary types when a model has surfaces, so B outside the sphere can leave
 the box. */
static void checkmolecules(simptr sim) {
	int total,n,m,d,nA,nB,*idents;
	enum MolecState *states;
	double *pos,r2;

	total=smolGetMolecules(sim,"all",MSall,NULL,NULL,NULL,0);
	CHECK(total==smolGetMoleculeCount(sim,"all",MSall));
	CHECK(smolGetMolecules(sim,"A",MSall,NULL,NULL,NULL,0)==smolGetMoleculeCount(sim,"A",MSall));
	CHECK(smolGetMolecules(sim,"B",MSsoln,NULL,NULL,NULL,0)==smolGetMoleculeCount(sim,"B",MSsoln));

	idents=(int*)calloc(total+1,sizeof(int));
	states=(enum MolecState*)calloc(total+1,sizeof(enum MolecState));
	pos=(double*)calloc(3*(total+1),sizeof(double));
	n=smolGetMolecules(sim,"all",MSall,idents,states,pos,total);
	CHECK(n==total);
	nA=nB=0;
	for(m=0;m<n;m++) {
		CHECK(states[m]==MSsoln);
		for(d=0;d<3;d++) CHECK(isfinite(pos[3*m+d]));
		if(idents[m]==smolGetSpeciesIndex(sim,"A")) {
			nA++;
			r2=0;
			for(d=0;d<3;d++) r2+=(pos[3*m+d]-5)*(pos[3*m+d]-5);
			CHECK(r2<=3.0*3.0+1e-9); }
		else if(idents[m]==smolGetSpeciesIndex(sim,"B")) nB++; }
	CHECK(nA==smolGetMoleculeCount(sim,"A",MSall));
	CHECK(nB==smolGetMoleculeCount(sim,"B",MSall));
	free(idents);
	free(states);
	free(pos);
	return; }


/* Checks that smolGetMoleculeCounts agrees with smolGetMoleculeCount. */
static void checkcounts(simptr sim) {
	int counts[3]={-1,-1,-1};

	CHECK(smolGetSpeciesCount(sim)==2);
	CHECK(smolGetMoleculeCounts(sim,MSall,counts)==ECok);
	CHECK(counts[1]==smolGetMoleculeCount(sim,"A",MSall));
	CHECK(counts[2]==smolGetMoleculeCount(sim,"B",MSall));
	CHECK(counts[0]==smolGetMoleculeCount(sim,"all",MSall) && counts[0]==counts[1]+counts[2]);
	CHECK(smolGetMoleculeCounts(sim,MSsoln,counts)==ECok);
	CHECK(counts[2]==smolGetMoleculeCount(sim,"B",MSsoln));
	CHECK(smolGetMoleculeCounts(sim,MSfront,counts)==ECok);
	CHECK(counts[0]==0 && counts[1]==0 && counts[2]==0);
	CHECK(smolGetMoleculeCounts(sim,MSall,NULL)==ECmissing);
	CHECK(smolGetMoleculeCounts(sim,(enum MolecState)99,counts)==ECsyntax);
	return; }


static void testloadedmodel(simptr sim) {
	double t0,t1,dt,tnow,low[3],high[3],color[4],size,thickness,points[24],front[3],pos[3*11];
	char types[6],method[STRCHAR];
	int steps,delay,idents[11],n,m;
	enum DrawMode mode;

	CHECK(smolGetDimension(sim)==3);

	CHECK(smolGetSimTimes(sim,&t0,&t1,&dt,&tnow)==ECok);
	CHECK(CLOSE(t0,0) && CLOSE(t1,1) && CLOSE(dt,0.01) && CLOSE(tnow,0));
	CHECK(smolGetSimTimes(sim,NULL,NULL,NULL,NULL)==ECok);

	CHECK(smolGetBoundaries(sim,low,high,types)==ECok);
	CHECK(CLOSE(low[0],0) && CLOSE(high[0],10) && CLOSE(low[2],0) && CLOSE(high[2],10));
	CHECK(types[0]=='r' && types[1]=='r' && types[2]=='r' && types[3]=='r');
	CHECK(types[4]=='p' && types[5]=='p');

	CHECK(smolGetGraphicsParams(sim,method,&steps,&delay)==ECok);
	CHECK(!strcmp(method,"opengl_good"));
	CHECK(steps==5);
	CHECK(smolGetBackgroundStyle(sim,color)==ECok);
	CHECK(CLOSE(color[0],0) && CLOSE(color[1],0) && CLOSE(color[2],0) && CLOSE(color[3],1));
	CHECK(smolGetFrameStyle(sim,&thickness,NULL)==ECok);
	CHECK(CLOSE(thickness,3));

	CHECK(smolGetSpeciesCount(sim)==2);
	CHECK(smolGetMoleculeStyle(sim,"A",MSsoln,&size,color)==ECok);
	CHECK(CLOSE(size,3) && CLOSE(color[0],1) && CLOSE(color[1],0) && CLOSE(color[2],0));
	CHECK(smolGetMoleculeStyle(sim,"B",MSsoln,&size,color)==ECok);
	CHECK(CLOSE(size,2) && CLOSE(color[2],1));
	CHECK(smolGetMoleculeStyle(sim,"all",MSsoln,&size,color)!=ECok);
	CHECK(smolGetMoleculeStyle(sim,"nonexistent",MSsoln,&size,color)!=ECok);
	CHECK(smolGetMoleculeStyle(sim,"A",MSall,&size,color)!=ECok);

	CHECK(smolGetMolecules(sim,"all",MSall,NULL,NULL,NULL,0)==80);
	CHECK(smolGetMolecules(sim,"A",MSsoln,NULL,NULL,NULL,0)==50);
	CHECK(smolGetMolecules(sim,"A",MSfront,NULL,NULL,NULL,0)==0);
	CHECK(smolGetMolecules(sim,"nonexistent",MSall,NULL,NULL,NULL,0)<0);

	/* A truncated request reports the full count and writes only maxmolecules. */
	for(m=0;m<11;m++) idents[m]=-99;
	for(m=0;m<3*11;m++) pos[m]=-99;
	n=smolGetMolecules(sim,"A",MSsoln,idents,NULL,pos,10);
	CHECK(n==50);
	for(m=0;m<10;m++) {
		CHECK(idents[m]==smolGetSpeciesIndex(sim,"A"));
		CHECK(CLOSE(pos[3*m],5) && CLOSE(pos[3*m+1],5) && CLOSE(pos[3*m+2],5)); }
	CHECK(idents[10]==-99);
	CHECK(pos[30]==-99);
	checkmolecules(sim);

	CHECK(smolGetSurfaceCount(sim)==1);
	CHECK(smolGetSurfaceStyle(sim,"membrane",PFfront,&mode,&thickness,color)==ECok);
	CHECK(mode==DMface);
	CHECK(CLOSE(thickness,2));
	CHECK(CLOSE(color[0],0) && CLOSE(color[1],1) && CLOSE(color[2],0) && CLOSE(color[3],0.5));
	CHECK(smolGetSurfaceStyle(sim,"membrane",PFback,&mode,NULL,color)==ECok);
	CHECK(mode==DMedge);
	CHECK(CLOSE(color[0],1) && CLOSE(color[1],1) && CLOSE(color[3],1));
	CHECK(smolGetSurfaceStyle(sim,"membrane",PFboth,&mode,NULL,NULL)!=ECok);
	CHECK(smolGetSurfaceStyle(sim,"nonexistent",PFfront,&mode,NULL,NULL)!=ECok);

	CHECK(smolGetPanelCount(sim,"membrane",PSall)==2);
	CHECK(smolGetPanelCount(sim,"membrane",PSsph)==1);
	CHECK(smolGetPanelCount(sim,"membrane",PSrect)==1);
	CHECK(smolGetPanelCount(sim,"membrane",PStri)==0);

	CHECK(smolGetPanelParams(sim,"membrane",PSsph,0,points,front)==2);
	CHECK(CLOSE(points[0],5) && CLOSE(points[1],5) && CLOSE(points[2],5));
	CHECK(CLOSE(points[3],3) && CLOSE(points[4],20) && CLOSE(points[5],15));
	CHECK(CLOSE(front[0],1));

	CHECK(smolGetPanelParams(sim,"membrane",PSrect,0,points,front)==8);
	CHECK(CLOSE(points[0],0) && CLOSE(points[1],0) && CLOSE(points[2],0));
	CHECK(CLOSE(front[0],1) && CLOSE(front[1],0));
	CHECK(smolGetPanelParams(sim,"membrane",PSrect,0,NULL,NULL)==8);
	CHECK(smolGetPanelParams(sim,"membrane",PSrect,1,points,front)==(int)ECbounds);
	CHECK(smolGetPanelParams(sim,"membrane",PSall,0,points,front)<0);
	return; }


/* A sim built through the API, with no graphics statements, reports Smoldyn's
 default graphics settings. */
/* Checks the mobility and reaction getters, and that changing a reaction rate
 or diffusion coefficient between time steps takes effect, as a graphical
 interface's sliders do. */
static void testchanges(void) {
	simptr sim;
	double low[1]={0},high[1]={100},pos[1]={50},difc,drift[1],difm[1],rate;
	const char *products[1]={"B"};
	enum MolecState pstates[1]={MSsoln};
	int k,idents[10];

	sim=smolNewSim(1,low,high);
	CHECK(sim!=NULL);
	if(!sim) return;
	CHECK(smolSetSimTimes(sim,0,100,0.1)==ECok);
	CHECK(smolSetRandomSeed(sim,7)==ECok);
	CHECK(smolAddSpecies(sim,"A",NULL)==ECok);
	CHECK(smolAddSpecies(sim,"B",NULL)==ECok);
	CHECK(smolSetSpeciesMobility(sim,"A",MSall,0,NULL,NULL)==ECok);
	CHECK(smolSetSpeciesMobility(sim,"B",MSall,0.5,NULL,NULL)==ECok);
	CHECK(smolAddReaction(sim,"r1","A",MSsoln,NULL,MSnone,1,products,pstates,0)==ECok);
	CHECK(smolAddSolutionMolecules(sim,"A",10,pos,pos)==ECok);
	CHECK(smolUpdateSim(sim)==ECok);

	CHECK(smolGetReactionCount(sim,0)==0);
	CHECK(smolGetReactionCount(sim,1)==1);
	CHECK(smolGetReactionCount(sim,2)==0);
	CHECK(smolGetReactionCount(sim,3)==(int)ECbounds);
	CHECK(smolGetSpeciesMobility(sim,"B",MSsoln,&difc,drift,difm)==ECok);
	CHECK(CLOSE(difc,0.5) && CLOSE(drift[0],0) && CLOSE(difm[0],sqrt(0.5)));
	CHECK(smolGetSpeciesMobility(sim,"B",MSbsoln,&difc,NULL,NULL)==ECok && CLOSE(difc,0.5));
	CHECK(smolGetSpeciesMobility(sim,"all",MSsoln,&difc,NULL,NULL)<0);
	CHECK(smolGetSpeciesMobility(sim,"B",MSall,&difc,NULL,NULL)==ECsyntax);

	for(k=0;k<20;k++) smolRunTimeStep(sim);
	CHECK(smolGetMoleculeCount(sim,"A",MSall)==10);	// rate 0: nothing reacts
	CHECK(smolGetMolecules(sim,"A",MSall,NULL,NULL,pos,1)==10 && CLOSE(pos[0],50));	// difc 0: nothing moves

	CHECK(smolSetReactionRate(sim,"r1",100,0)==ECok);
	CHECK(smolGetReactionRate(sim,"r1",&rate)==ECok && CLOSE(rate,100));
	CHECK(smolSetSpeciesMobility(sim,"A",MSsoln,10,NULL,NULL)==ECok);
	CHECK(smolGetSpeciesMobility(sim,"A",MSsoln,&difc,NULL,NULL)==ECok && CLOSE(difc,10));
	smolRunTimeStep(sim);
	CHECK(smolGetMolecules(sim,"all",MSall,idents,NULL,NULL,10)==10);
	CHECK(smolGetMoleculeCount(sim,"B",MSall)==10);	// probability 1-exp(-10) per step
	smolFreeSim(sim);
	return; }


static const char *FilamentText=
	"dim 2\n"
	"boundaries x -2 2 r\n"
	"boundaries y -2 2 r\n"
	"time_start 0\n"
	"time_stop 1\n"
	"time_step 0.01\n"
	"start_filament_type plain\n"
	"color blue\n"
	"thickness 3\n"
	"polygon ve\n"
	"end_filament_type\n"
	"start_filament_type empty\n"
	"color 1 0 0 0.5\n"
	"polygon face\n"
	"end_filament_type\n"
	"start_filament plain:f1\n"
	"first_segment 0 0  1 0\n"
	"add_segment 1 1\n"
	"add_segment 1 1\n"
	"end_filament\n"
	"end_file\n";


/* testfilaments tests the filament getters on a 2D model with two filament
types, one of which has a filament of 3 segments. */
static void testfilaments(void) {
	const char *filename="testgetters_filaments.txt";
	FILE *fptr;
	simptr sim;
	char name[STRCHAR];
	enum DrawMode mode;
	double thickness,color[4],shiny,nodes[8*2];
	int n;

	fptr=fopen(filename,"w");
	if(!fptr) return;
	fputs(FilamentText,fptr);
	fclose(fptr);
	sim=smolPrepareSimFromFile(NULL,filename,"qt");
	remove(filename);
	CHECK(sim!=NULL);
	if(!sim) return;

	CHECK(smolGetFilamentTypeCount(sim)==2);
	CHECK(smolGetFilamentTypeName(sim,0,name)!=NULL && !strcmp(name,"plain"));
	CHECK(smolGetFilamentTypeName(sim,1,name)!=NULL && !strcmp(name,"empty"));
	CHECK(smolGetFilamentTypeName(sim,2,name)==NULL);
	CHECK(smolGetFilamentTypeStyle(sim,"plain",&mode,&thickness,color,&shiny)==ECok);
	CHECK(mode==DMve && CLOSE(thickness,3));
	CHECK(CLOSE(color[0],0) && CLOSE(color[1],0) && CLOSE(color[2],1) && CLOSE(color[3],1));
	CHECK(smolGetFilamentTypeStyle(sim,"empty",&mode,NULL,color,NULL)==ECok);
	CHECK(mode==DMface && CLOSE(color[0],1) && CLOSE(color[3],0.5));
	CHECK(smolGetFilamentTypeStyle(sim,"nothing",&mode,NULL,NULL,NULL)==ECnonexist);

	CHECK(smolGetFilamentCount(sim,"plain")==1);
	CHECK(smolGetFilamentCount(sim,"empty")==0);
	CHECK(smolGetFilamentCount(sim,"nothing")==(int)ECnonexist);
	CHECK(smolGetFilamentNodes(sim,"plain",0,NULL,0)==4);
	n=smolGetFilamentNodes(sim,"plain",0,nodes,8);
	CHECK(n==4);
	CHECK(CLOSE(nodes[0],0) && CLOSE(nodes[1],0) && CLOSE(nodes[2],1) && CLOSE(nodes[3],0));
	CHECK(CLOSE(hypot(nodes[4]-nodes[2],nodes[5]-nodes[3]),1));			// segments of length 1
	CHECK(CLOSE(hypot(nodes[6]-nodes[4],nodes[7]-nodes[5]),1));
	CHECK(smolGetFilamentNodes(sim,"plain",1,nodes,8)==(int)ECbounds);
	CHECK(smolGetFilamentNodes(sim,"plain",-1,nodes,8)==(int)ECbounds);

	CHECK(smolRunTimeStep(sim)==ECok);
	CHECK(smolGetFilamentNodes(sim,"plain",0,nodes,8)==4);
	smolFreeSim(sim);

	sim=smolNewSim(2,(double[]){0,0},(double[]){1,1});
	CHECK(smolGetFilamentTypeCount(sim)==0);
	CHECK(smolGetFilamentCount(sim,"plain")==(int)ECnonexist);
	smolFreeSim(sim);
	return; }


static void testdefaults(void) {
	simptr sim;
	double low[2]={-1,-2},high[2]={3,4},lowout[2],highout[2],color[4],thickness;
	char method[STRCHAR],path[STRCHARLONG],data[]="data.txt",log[]="log",out[]="stdout";
	int steps,delay,append;

	sim=smolNewSim(2,low,high);
	CHECK(sim!=NULL);
	if(!sim) return;
	CHECK(smolGetDimension(sim)==2);
	CHECK(smolGetBoundaries(sim,lowout,highout,NULL)==ECok);
	CHECK(CLOSE(lowout[0],-1) && CLOSE(lowout[1],-2) && CLOSE(highout[0],3) && CLOSE(highout[1],4));
	CHECK(smolGetGraphicsParams(sim,method,&steps,&delay)==ECok);
	CHECK(!strcmp(method,"none"));
	CHECK(smolGetBackgroundStyle(sim,color)==ECok);
	CHECK(CLOSE(color[0],1) && CLOSE(color[1],1) && CLOSE(color[2],1) && CLOSE(color[3],1));
	CHECK(smolGetFrameStyle(sim,&thickness,color)==ECok);
	CHECK(CLOSE(thickness,2) && CLOSE(color[0],0));
	CHECK(smolGetSpeciesCount(sim)==0);
	CHECK(smolGetSurfaceCount(sim)==0);
	CHECK(smolGetMolecules(sim,"all",MSall,NULL,NULL,NULL,0)==0);
	{ int none[1]={-1};
	CHECK(smolGetMoleculeCounts(sim,MSall,none)==ECok && none[0]==0); }

	CHECK(smolGetOutputFileCount(sim)==0);
	CHECK(smolSetOutputPath(sim,"results/")==ECok);
	CHECK(smolAddOutputFile(sim,data,3,0)==ECok);
	CHECK(smolAddOutputFile(sim,log,-1,1)==ECok);
	CHECK(smolAddOutputFile(sim,out,-1,0)==ECok);
	CHECK(smolGetOutputFileCount(sim)==3);
	CHECK(smolGetOutputFileInfo(sim,0,path,&append)==ECok);
	CHECK(!strcmp(path,"results/data_003.txt") && append==0);
	CHECK(smolGetOutputFileInfo(sim,1,path,&append)==ECok);
	CHECK(!strcmp(path,"results/log") && append==1);
	CHECK(smolGetOutputFileInfo(sim,2,path,NULL)==ECok);
	CHECK(!strcmp(path,"stdout"));
	CHECK(smolGetOutputFileInfo(sim,3,path,&append)==ECbounds);
	CHECK(smolGetOutputFileInfo(sim,-1,NULL,NULL)==ECbounds);
	smolFreeSim(sim);
	return; }


int main(void) {
	const char *filename="testgetters_model.txt";
	struct LogCapture capture={0,0};
	FILE *fptr;
	simptr sim;
	double tnow;

	smolSetDebugMode(0);										// the test provokes errors on purpose
	smolSetLogCallback(logcallback,&capture);

	CHECK(smolGetDimension(NULL)<0);
	CHECK(smolGetMolecules(NULL,"all",MSall,NULL,NULL,NULL,0)<0);

	fptr=fopen(filename,"w");
	if(!fptr) {
		fprintf(stderr,"cannot write %s\n",filename);
		return 1; }
	fputs(ModelText,fptr);
	fclose(fptr);

	sim=smolPrepareSimFromFile(NULL,filename,"qt");
	remove(filename);
	CHECK(sim!=NULL);
	if(sim) {
		CHECK(capture.sawuserdata && capture.nmessages>0);
		testloadedmodel(sim);
		checkcounts(sim);

		CHECK(smolRunSimUntil(sim,0.5)==ECok);
		CHECK(smolGetSimTimes(sim,NULL,NULL,NULL,&tnow)==ECok);
		CHECK(tnow>0.49 && tnow<0.51);
		CHECK(smolGetMoleculeCount(sim,"B",MSall)>30);		// the reaction has converted some A
		checkmolecules(sim);
		checkcounts(sim);
		smolFreeSim(sim); }

	testdefaults();
	testchanges();
	testfilaments();

	smolSetLogCallback(NULL,NULL);
	if(Failures) {
		fprintf(stderr,"testgetters: %d check(s) failed\n",Failures);
		return 1; }
	printf("testgetters: all checks passed\n");
	return 0; }
