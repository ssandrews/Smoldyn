/* Tests that running a simulation one time step at a time with smolRunTimeStep
 gives the same results as running it all at once with smolRunSim, including
 runtime commands. Commands that run every time step ('E') used to run twice
 per step, and commands timed by iteration ('N') ran at twice their rate,
 because each call ran the commands for the current time again.

 The test writes a model with several kinds of commands, runs it both ways
 with the same random seed, and compares the output files. It returns 0 if
 they are identical and 1 otherwise. */

#include <libsmoldyn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *ModelFormat=
	"dim 2\n"
	"boundaries 0 0 10 r\n"
	"boundaries 1 0 10 r\n"
	"species A B\n"
	"difc A 1\n"
	"difc B 1\n"
	"time_start 0\n"
	"time_stop 1\n"
	"time_step 0.01\n"
	"random_seed 7\n"
	"mol 100 A u u\n"
	"reaction r1 A -> B 2\n"
	"output_files %severy.txt %sn10.txt %stimed.txt\n"
	"cmd E molcount %severy.txt\n"
	"cmd N 10 molcount %sn10.txt\n"
	"cmd i 0 1 0.1 molcount %stimed.txt\n"
	"cmd A molcount %stimed.txt\n"
	"end_file\n";

static const char *Outputs[]={"every.txt","n10.txt","timed.txt"};


/* Writes the model with output files named with prefix, and loads it. */
static simptr loadmodel(const char *prefix) {
	char filename[256];
	FILE *fptr;
	simptr sim;

	snprintf(filename,sizeof(filename),"%smodel.txt",prefix);
	fptr=fopen(filename,"w");
	if(!fptr) return NULL;
	fprintf(fptr,ModelFormat,prefix,prefix,prefix,prefix,prefix,prefix,prefix);
	fclose(fptr);
	sim=smolPrepareSimFromFile(NULL,filename,"qt");
	remove(filename);
	return sim; }


/* Returns the contents of a file, which the caller frees, or NULL. */
static char *readfile(const char *filename) {
	FILE *fptr;
	long size;
	char *text;

	fptr=fopen(filename,"rb");
	if(!fptr) return NULL;
	fseek(fptr,0,SEEK_END);
	size=ftell(fptr);
	fseek(fptr,0,SEEK_SET);
	text=(char*)calloc(size+1,1);
	if(text && fread(text,1,size,fptr)!=(size_t)size) {
		free(text);
		text=NULL; }
	fclose(fptr);
	return text; }


int main(void) {
	simptr sim;
	enum ErrorCode er;
	int i,steps,failures;
	char name1[256],name2[256],*text1,*text2;

	smolSetDebugMode(0);
	failures=0;

	sim=loadmodel("whole_");									// run all at once
	if(!sim) {
		fprintf(stderr,"teststepping: cannot load model\n");
		return 1; }
	smolRunSim(sim);
	smolFreeSim(sim);													// closes the output files

	sim=loadmodel("stepped_");								// run one step at a time
	if(!sim) {
		fprintf(stderr,"teststepping: cannot load model\n");
		return 1; }
	smolOpenOutputFiles(sim,1);
	steps=0;
	while((er=smolRunTimeStep(sim))==ECok) steps++;
	smolFreeSim(sim);
	if(er!=ECnotify || steps!=99) {						// the 100th step finishes the simulation
		fprintf(stderr,"teststepping: stepping ended with code %d after %d steps\n",(int)er,steps);
		failures++; }

	for(i=0;i<3;i++) {
		snprintf(name1,sizeof(name1),"whole_%s",Outputs[i]);
		snprintf(name2,sizeof(name2),"stepped_%s",Outputs[i]);
		text1=readfile(name1);
		text2=readfile(name2);
		if(!text1 || !text2 || !text1[0] || strcmp(text1,text2)) {
			fprintf(stderr,"teststepping: %s and %s differ\n",name1,name2);
			failures++; }
		free(text1);
		free(text2);
		remove(name1);
		remove(name2); }

	if(failures) return 1;
	printf("teststepping: all checks passed\n");
	return 0; }
