import sys; sys.path.insert(0,'/tmp/claude-0/s/789531303559/scratchpad/blend')
from kit import *; from men import *; import units
BG={'bloc':'#d9aa10','union':'#8a4bb0','guard':'#2b6480'}; EARTH={'bloc':'#5a4a35','union':'#6b5a63','guard':'#5e5038'}
def stage(f,R,m):
    m['plinth']=mat('plinth','#2a1a10',0,.3,0,.0,coat=.6,scale=R*.5)
    ground(R,m,EARTH[f])
    c=srgb(BG[f]); bk=D.materials.new('bk'); bk.use_nodes=True; p=bk.node_tree.nodes['Principled BSDF']; p.inputs['Base Color'].default_value=c; p.inputs['Roughness'].default_value=.8
    prof=[(-30,0)]+[(6+4*math.sin(a),4-4*math.cos(a)) for a in[i*pi/2/16 for i in range(17)]]+[(10,60)]
    with at(z=-.32*1.0,rz=math.radians(130),s=R*.55): prism([(p_[0],p_[1]) for p_ in prof]+[(11,60),(11,-1),(-30,-1)],120,mt=bk,b=0)
U_EL={}
def go(name,out,w=1200,h=900,spp=48):
    reset(); m=P(); f,fn,R,to,dist,lens=units.U[name]; 
    stage(f,R,m); fn(m); world((.55,.62,.75),.35)
    d=R
    area(210*d*d,(d*2.2,-d*2.4,d*3.0),(0,0,d*.3),d*1.6,(1,.9,.76)); area(45*d*d,(-d*3,-d*1.0,d*1.6),(0,0,d*.3),d*2.2,(.62,.78,1)); area(190*d*d,(-d*1.6,d*2.4,d*2.6),(0,0,d*.4),d*1.0,(1,.82,.6) if f!='union' else (1,.7,.9))
    az=math.radians(-38); el=math.radians(U_EL.get(name,20)); L=dist*R
    cam((to[0]+L*math.cos(el)*math.cos(az),to[1]+L*math.cos(el)*math.sin(az),to[2]+L*math.sin(el)),to,lens,f=None)
    render(out,w,h,spp)
if __name__=='__main__':
    a=sys.argv[1:]; q=float(a[0])
    for n in a[1:]: go(n,f'/tmp/claude-0/s/789531303559/scratchpad/blend/out/{n}.png',int(1200*q),int(900*q),int(8+56*q))
