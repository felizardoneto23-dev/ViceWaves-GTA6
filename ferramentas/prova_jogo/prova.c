#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <math.h>
#include <sys/mman.h>
#include <fcntl.h>
#include <unistd.h>
#define MS __attribute__((ms_abi))
#define B 0x140000000ULL
static uint8_t*img=(uint8_t*)B;
static float MS my_exp2(float x){return exp2f(x);}
int main(int c,char**v){
  FILE*f=fopen(v[1],"rb"); uint8_t h[4096]; fread(h,1,4096,f);
  uint32_t pe=*(uint32_t*)(h+0x3c); int n=*(uint16_t*)(h+pe+6); int os=*(uint16_t*)(h+pe+20); uint32_t size=*(uint32_t*)(h+pe+24+56);
  void*m=mmap((void*)B,size,PROT_READ|PROT_WRITE|PROT_EXEC,MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED_NOREPLACE|MAP_NORESERVE,-1,0);
  if(m!=(void*)B){perror("mmap");return 1;}
  uint8_t*s=h+pe+24+os;
  for(int i=0;i<n;i++,s+=40){uint32_t va=*(uint32_t*)(s+12),rs=*(uint32_t*)(s+16),ro=*(uint32_t*)(s+20); if(rs){fseek(f,ro,0);fread(img+va,1,rs,f);}}
  *(float*)(img+0x0764B478)=24.954111f; *(uint32_t*)(img+0x0764B478)=0x41c7a205; /* 0x05AD0E58 */
  float (MS*scale)(float,float,float)=(void*)(B+0x04DAFB70);
  float (MS*att)(float,void*)=(void*)(B+0x04DB0410);
  struct{float r;int q;uint8_t in;}par={0,1,0};
  float ss[]={0.25f,0.5f,1,1.5f,2,4};
  for(int k=0;k<6;k++) for(float d=0;d<=70;d+=0.25f){ float m2=scale(ss[k],d,0); printf("D %g %g %.7g %.7g\n",ss[k],d,m2,att(m2,&par)); }
  /* posicao guardada em pedaco + quadrado do mapa (0x04DC3790) */
  void (MS*mundo)(void*,void*)=(void*)(B+0x04DC3790);
  srand(3);
  for(int it=0;it<500;it++){ _Alignas(16) float in[4],out[4]; short c2[2]={(short)(rand()%600-300),(short)(rand()%600-300)};
    for(int k=0;k<3;k++) in[k]=(rand()/(float)RAND_MAX-0.5f)*32; memcpy(in+3,c2,4); mundo(in,out);
    printf("P %.9g %.9g %.9g %d %d %.9g %.9g %.9g\n",in[0],in[1],in[2],c2[0],c2[1],out[0],out[1],out[2]); }
  /* mistura fechado/aberto 0x051729D0: voz e som de mentira */
  uint8_t*P=calloc(1,0x9000),*snd=calloc(1,0x1000),*voz=calloc(1,0x1000);
  *(uint64_t*)(img+0x0AB73AA0)=(uint64_t)P; *(uint32_t*)(img+0x0AB73A8C)=0x700; *(uint32_t*)(img+0x0AB73A88)=0x400; *(uint32_t*)(img+0x0764E82C)=0;
  *(uint64_t*)(P+0x8ab8)=(uint64_t)snd; *(uint64_t*)(P+0x8ac0)=(uint64_t)voz; *(uint32_t*)(P+0x6208)=1;
  memcpy(img+0x04E66270,"\x31\xc0\xc3",3); /* sem curva de giro de motor */
  {uint8_t*q=img+0x05F40830;q[0]=0x48;q[1]=0xB8;*(uint64_t*)(q+2)=(uint64_t)my_exp2;q[10]=0xFF;q[11]=0xE0;}
  uint32_t hd[2]={1,0};
  void (MS*mix)(void*,void*,float,float)=(void*)(B+0x051729D0);
  srand(7);
  #define R(a,b) ((a)+((b)-(a))*(rand()/(float)RAND_MAX))
  for(int it=0;it<400;it++){
    float set[80]; memset(set,0,sizeof set); float*x=(float*)((char*)set+0x30);
    x[0]=R(-20,0);x[1]=R(-10,3); x[2]=R(0,1);x[3]=R(0,1); x[4]=R(150,6000);x[5]=R(2000,20000); x[6]=R(.3,2);x[7]=R(.3,2);
    x[8]=R(50,300);x[9]=R(50,300);x[10]=R(-9,9);x[11]=R(-9,9);x[12]=R(.4,3);x[13]=R(.4,3);
    x[14]=R(500,5000);x[15]=R(500,5000);x[16]=R(-9,9);x[17]=R(-9,9);x[18]=R(.4,3);x[19]=R(.4,3);
    x[20]=it%3?R(20,300):0;x[21]=it%5?R(20,300):0;x[22]=R(.3,2);x[23]=R(.3,2);x[24]=R(0,1);x[25]=R(0,1); x[26]=0;x[27]=0; x[28]=0;
    float t=it%10==0?0:it%10==1?1:R(0,1);
    mix(set,hd,t,0);
    uint8_t*z=voz; 
    printf("M %.9g",t); for(int i=0;i<28;i++)printf(" %.9g",x[i]);
    _Float16 vol=*(_Float16*)(z+0x3aa);
    printf(" | %.6g %u %u %u %u %.7g %.7g %u %.7g %.7g %u\n",(float)vol,*(uint16_t*)(z+0x3c4),*(uint16_t*)(z+0x3c6),*(uint16_t*)(z+0x3c8),*(uint16_t*)(z+0x3ca),
      *(float*)(z+0x35c),*(float*)(z+0x360),*(uint16_t*)(z+0x364),*(float*)(z+0x36c),*(float*)(z+0x370),*(uint16_t*)(z+0x374));
  }
}
