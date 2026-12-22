"""Finish the renders: bloom, contrast and a small colour grade per look."""
import os,sys
import numpy as np
from PIL import Image,ImageFilter
OUT=sys.argv[1]
# contrast, saturation, shadow tint, highlight tint, bloom, vignette
G={'grit':(.35,.92,(-.01,0,.015),(.015,.008,-.008),.3,.16),'paint':(.25,1.05,(0,0,.015),(.01,.005,-.005),.25,.08),
'clean':(.3,.95,(-.015,.0,.025),(.01,.005,-.01),.3,.12),'blend':(.42,.96,(-.025,.004,.04),(.012,.004,-.006),.35,.14)}
def blur(a,r): return np.asarray(Image.fromarray((np.clip(a,0,1)*255).astype('uint8')).filter(ImageFilter.GaussianBlur(r)),dtype='float32')/255
for l,(c,s,sh,hi,b,v) in G.items():
    for n in ('line','battle','top'):
        a=np.asarray(Image.open(f'final/{l}_{n}.png').convert('RGB'),dtype='float32')/255
        lo,top=np.percentile(a.mean(-1),(.3,99.7)); a=np.clip((a-lo*.8)/(max(top,.8)-lo*.8),0,1)
        a=a+(a*a*(3-2*a)-a)*c
        a=np.clip(a,0,1)**(np.log(max(.36,a.mean()))/np.log(a.mean()))  # keep dark views readable
        L=a.mean(-1,keepdims=True); a=L+(a-L)*s; a=a+np.array(sh)*(1-L)**2+np.array(hi)*L
        m=np.clip((a.max(-1,keepdims=True)-.85)/.15,0,1)*a; a=1-(1-np.clip(a,0,1))*(1-np.clip((blur(m,5)*.4+blur(m,24)*.4)*b,0,1))
        h,w,_=a.shape; X,Y=np.meshgrid(np.linspace(-1,1,w),np.linspace(-1,1,h)); a=a*(1-v*np.clip(X*X+Y*Y-.4,0,1.6)/1.6)[...,None]
        Image.fromarray((np.clip(a,0,1)*255+.5).astype('uint8')).save(f'{OUT}/{l}_{n}.jpg',quality=88,optimize=True,progressive=True)
