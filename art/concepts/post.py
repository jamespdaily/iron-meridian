import sys,os,glob
import numpy as np
from PIL import Image,ImageFilter
F='final/';O='../page/'
def bl(a,r): return np.stack([np.asarray(Image.fromarray(a[...,c].astype('float32'),'F').resize((a.shape[1]//4,a.shape[0]//4),Image.BILINEAR).filter(ImageFilter.GaussianBlur(r/4)) if False else Image.fromarray((np.clip(a[...,c],0,1)*255).astype('uint8')).filter(ImageFilter.GaussianBlur(r)),dtype='float32')/255 for c in range(3)],-1)
def load(p): return np.asarray(Image.open(p).convert('RGB'),dtype='float32')/255
def bloom(a,k,t=.72): m=np.clip((a.max(-1,keepdims=True)-t)/(1-t),0,1)*a; b=bl(m,6)*.5+bl(m,22)*.6+bl(m,60)*.5; return 1-(1-a)*(1-np.clip(b*k,0,1))
def save(a,n,q=88): Image.fromarray((np.clip(a,0,1)*255+.5).astype('uint8')).save(O+n,quality=q,optimize=True,progressive=True)
for p in glob.glob(F+'*.png'):
    n=os.path.basename(p)[:-4]; a=load(p)
    if n.startswith('step'): save(a,n+'.jpg')
    else: save(bloom(a,.45,.8),n+'.jpg',86)
if os.path.exists(F+'step5.png'):
    a=bloom(load(F+'step5.png'),.85); h,w,_=a.shape; y=np.linspace(0,1,h)[:,None,None]
    d=np.clip(np.abs(y-.62)/.4-.45,0,1); s1,s2=bl(a,3),bl(a,7); a=np.where(d<.5,a*(1-2*d)+s1*2*d,s1*(2-2*d)+s2*(2*d-1))
    l=a.mean(-1,keepdims=True); a=l+(a-l)*1.12; a=a+(np.array([-.03,.0,.05])*(1-l)**2*.6+np.array([.05,.015,-.04])*l*.7); a=np.clip(a,0,1); a=a+(a*a*(3-2*a)-a)*.45
    X,Y=np.meshgrid(np.linspace(-1,1,w),np.linspace(-1,1,h)); a*=(1-.30*np.clip((X*X+Y*Y)-.45,0,1.5)/1.5*1.6)[...,None]; save(a,'step6.jpg',90)
if os.path.exists(O+'now.png'): save(load(O+'now.png'),'now.jpg')
