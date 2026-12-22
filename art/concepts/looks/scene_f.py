import sys; sys.path.insert(0,'/tmp/claude-0/s/789531303559/scratchpad/sty')
from kit import *; from men import *; import units as U, men
def height(x,y):
    c=y-(-9+5*math.sin(x*.045)+1.5*math.sin(x*.13))      # river centre line
    d=abs(c); h=noise.fractal(V((x*.035,y*.035,1.7)),1,2,5)*1.5+noise.fractal(V((x*.35,y*.35,5)),1,2,4)*.10
    bank=max(0,min(1,(d-4.6)/4.)); bank=bank*bank*(3-2*bank); h=h*bank*.55+(-1.5)*(1-bank)+.12*bank
    if y>26: h+=((y-26)*.055)**1.5*(1+noise.noise(V((x*.03,y*.03,0))))
    return h
def scene(L,shot,w,h,spp,out):
    step=6; reset(); STY.update(L['sty']); C=L['col']; PLAIN[0]=step<1; m=P(); rnd=random.Random(5)
    # ---- ground
    g=D.materials.new('ground'); g.use_nodes=True; k=N(g); p=k.n['Principled BSDF']
    if step<1: p.inputs['Base Color'].default_value=srgb('#6d6247'); p.inputs['Roughness'].default_value=.95
    else:
        geo=k.a('NewGeometry'); pos=geo.outputs['Position']; z=k.a('SeparateXYZ',{0:pos}).outputs[2]
        n1=k.a('TexNoise',{'Vector':pos,'Scale':.16,'Detail':7.,'Roughness':.62}).outputs[0]; n2=k.a('TexNoise',{'Vector':pos,'Scale':2.6,'Detail':8.,'Roughness':.68}).outputs[0]; v=k.a('TexVoronoi',{'Vector':pos,'Scale':7.}).outputs[0]
        mud=k.mix(n2,srgb(C[0]),srgb(C[1])); grass=k.mix(n2,srgb(C[2]),srgb(C[3])); f=k.ramp(k.math('ADD',n1,k.math('MULTIPLY',n2,.25)),L['grass'],L['grass']+.1)
        col=k.mix(f,mud,grass); shore=k.ramp(z,.0,-.45); col=k.mix(shore,col,srgb(C[4])); col=k.mix(k.ramp(v,.12,.05),col,srgb('#7d7564'))
        r=k.math('SUBTRACT',.95,k.math('MULTIPLY',shore,.35)); h_=k.math('ADD',k.math('MULTIPLY',n2,1.),k.math('MULTIPLY',k.ramp(v,.0,.2),-.25))
        if L.get('water',1):
            wet=k.math('MULTIPLY',k.ramp(k.a('TexNoise',{'Vector':pos,'Scale':.42,'Detail':3.}).outputs[0],.54,.575),k.math('SUBTRACT',1.,f),True); wet=k.math('MULTIPLY',wet,k.ramp(k.a('SeparateXYZ',{0:geo.outputs['Normal']}).outputs[2],.94,.985),True)
            col=k.mix(k.math('MULTIPLY',wet,.7),col,srgb('#18130d')); r=k.mix(wet,k.a('CombineColor',{0:r,1:r,2:r}).outputs[0],(.03,.03,.03,1)); st=k.math('SUBTRACT',.75,k.math('MULTIPLY',wet,.74))
        else: st=.75
        if L['sty']['k']=='paint':
            wv=k.a('VectorMath',{0:k.a('TexNoise',{'Vector':pos,'Scale':.8,'Detail':2.}).outputs[1],'Scale':1.4},operation='SCALE').outputs[0]; vv=k.a('VectorMath',{0:pos,1:wv},operation='ADD').outputs[0]
            q1=k.a('RGBToBW',{0:k.a('TexVoronoi',{'Vector':vv,'Scale':1.1},feature='SMOOTH_F1').outputs[1]}).outputs[0]; q2=k.a('RGBToBW',{0:k.a('TexVoronoi',{'Vector':vv,'Scale':3.4},feature='SMOOTH_F1').outputs[1]}).outputs[0]; q=k.math('ADD',k.math('MULTIPLY',q1,.6),k.math('MULTIPLY',q2,.4)); qq=k.ramp(q,.32,.66)
            g2=k.mix(qq,srgb(C[2]),srgb(C[3])); m2=k.mix(qq,srgb(C[0]),srgb(C[1])); col=k.mix(k.ramp(k.math('ADD',n1,k.math('MULTIPLY',q,.12)),.50,.53),m2,g2); col=k.mix(shore,col,srgb('#c9a066')); r=k.math('ADD',.9,0.); h_=q
        b=k.a('Bump',{'Height':h_,'Strength':st,'Distance':.14}); k.l.new(b.outputs[0],p.inputs['Normal']); k.l.new(col,p.inputs['Base Color']); k.l.new(r,p.inputs['Roughness'])
    def f(bm):
        X=[-75+150*i/330 for i in range(331)]; Y=[-28+130*(j/300)**1.5 for j in range(301)]
        q=[[bm.verts.new((x,y,height(x,y))) for x in X] for y in Y]
        for a,b in zip(q,q[1:]):
            for i in range(330): bm.faces.new((a[i],a[i+1],b[i+1],b[i]))
    obj(bm2(f),g)
    # ---- water
    wm=D.materials.new('water'); wm.use_nodes=True; k=N(wm); p=k.n['Principled BSDF']
    if step<3: p.inputs['Base Color'].default_value=srgb('#3f5560'); p.inputs['Roughness'].default_value=.7
    else:
        pos=k.a('NewGeometry').outputs['Position']; mp=k.a('Mapping',{'Vector':pos,'Scale':(.7,1.6,1.)}).outputs[0]
        a=k.a('TexNoise',{'Vector':mp,'Scale':1.1,'Detail':5.,'Distortion':.6}).outputs[0]; b=k.a('Bump',{'Height':a,'Strength':.22,'Distance':.16}); k.l.new(b.outputs[0],p.inputs['Normal'])
        ao=k.a('AmbientOcclusion',{'Distance':1.1},samples=8).outputs['AO']; n=k.a('TexNoise',{'Vector':pos,'Scale':5.,'Detail':6.}).outputs[0]; fo=k.math('MULTIPLY',k.ramp(ao,.72,.52),k.ramp(n,.45,.6),True)
        k.l.new(k.mix(fo,srgb(C[5]),srgb(C[6])),p.inputs['Base Color']); k.l.new(k.math('ADD',.035,k.math('MULTIPLY',fo,.6)),p.inputs['Roughness']); p.inputs['IOR'].default_value=1.45
    if L.get('water',1): box(170,60,.02,0,-8,-.62,wm,0)
    G=lambda x,y,dz=0:(x,y,height(x,y)+dz)
    # ---- ruined works
    br=D.materials.new('brick'); br.use_nodes=True; k=N(br); p=k.n['Principled BSDF']; p.inputs['Roughness'].default_value=.92
    if step<1: p.inputs['Base Color'].default_value=srgb('#74503f')
    else:
        t=k.a('TexCoord').outputs['Object']; s_=k.a('SeparateXYZ',{0:t}); uv=k.a('CombineXYZ',{0:k.math('ADD',s_.outputs[0],s_.outputs[1]),1:s_.outputs[2]}).outputs[0]
        bk=k.a('TexBrick',{'Vector':uv,'Color1':srgb(C[8]),'Color2':srgb(C[9]),'Mortar':srgb('#8b8071'),'Scale':L.get('brick',1.6),'Mortar Size':L.get('mortar',.02),'Brick Width':.5,'Row Height':.18}); n=k.a('TexNoise',{'Vector':t,'Scale':.8,'Detail':8.}).outputs[0]
        k.l.new(k.mix(k.ramp(n,.45,.75),bk.outputs[0],srgb('#241c18')),p.inputs['Base Color']); b=k.a('Bump',{'Height':bk.outputs[1],'Strength':.6,'Distance':.03},invert=True); k.l.new(b.outputs[0],p.inputs['Normal'])
    def wall(L,H,brk,seed):
        r=random.Random(seed); n=int(L/3.2)
        for i in range(n):
            x=-L/2+3.2*(i+.5); hh=H*(1-brk*abs(noise.noise(V((i*.7,seed,0))))*1.6-brk*.3*r.random())
            box(1.1,.55,hh,x-1.05,0,hh/2,br,.03); box(1.1,.55,min(hh,1.3),x+.0,0,min(hh,1.3)/2,br,.03) if 0 else None
            box(2.1,.5,1.2,x+.55,0,.6,br,.03)
            if hh>4.6: box(2.1,.5,.8,x+.55,0,4.1,br,.03)
            if hh>7.2: box(2.1,.5,hh-6.6,x+.55,0,(hh+6.6)/2,br,.03)
            if hh>4.6 and r.random()<.7: [box(.06,.08,2.5,x+.1+.45*q,0,2.45,m['iron'],0) for q in range(3)]; box(2.1,.08,.06,x+.55,0,2.4,m['iron'],0)
            for q in range(3): sz=.25+.5*r.random(); box(sz*1.4,sz,sz*.7,x+r.uniform(-1.5,1.5),-.6-1.6*r.random(),sz*.2,br,.03,rz=r.random()*3,rx=r.random())
    W_=L.get('works',1)
    if W_:
     with at(*G(-3,19,-.3)): wall(30,9.5,.75,3)
     with at(*G(-18,27,-.3),rz=pi/2): wall(16,9.5,.6,7)
     with at(*G(-1,33,-.3)): wall(32,11,.8,11)
     with at(*G(13.5,24,-.5)): lathe([(2.0,0),(2.1,1.2),(1.7,1.5),(1.05,17),(1.25,17.4),(1.25,18.3),(1.0,18.3),(.85,16)],mt=br,seg=40); [ring(1.75-.045*q,.06,0,0,2.6+2.6*q,m['iron']) for q in range(6)]
     with at(*G(-27,30,-.5)): lathe([(2.0,0),(1.6,1.5),(1.25,11.2),(1.0,12.0),(.8,11)],mt=br,seg=40)
    for q in range(5 if W_ else 0): beam((-15+6*q,19,7.5+(q%2)*.8),(-15+6*q+rnd.uniform(-2,2),32,8.5-rnd.random()*5),.25,.35,m['rust'],.02)
    # ---- dead trees, poles, traps
    bark=mat('bark','#2f2620',0,.95,0,0,bump=.5)
    def tree(p,l,r,d,n,rr):
        q=p+d*l; limb(p,q,r,r*.72,bark,seg=8)
        if not n and L.get('leaf') and rr.random()<.5: sph(rr.uniform(.6,1.15),*q,mat('leaf%d'%rr.randrange(3),L['leaf'][rr.randrange(3)],0,.9,0,0,scale=2.),(1.2,1.2,.75))
        if n: 
            for _ in range(2 if n<4 else 3): e=(d+V((rr.uniform(-.7,.7),rr.uniform(-.7,.7),rr.uniform(-.15,.4)))).normalized(); tree(q,l*rr.uniform(.6,.85),r*.66,e,n-1,rr)
    for i,(x,y,s) in enumerate(((-24,6,1),(-33,15,1.2),(26,12,1.1),(33,20,1.3),(20,33,1.2),(-40,30,1.3),(39,31,1.2),(-21,-2.0,.7))): tree(V(G(x,y,-.2)),2.6*s,.2*s,V((.05,0,1)),4,random.Random(i+2))
    for i in range(5):
        x,y=-38+17*i,13.5+.6*i; 
        if i in(1,2): continue
        with at(*G(x,y,-.3),ry=.05*(i%2*2-1)): cyl(.13,7.5,0,0,3.75,bark); box(.12,2.0,.12,0,0,6.9,bark,.01); [cyl(.05,.16,0,s,7.04,m['cream'],seg=12) for s in(-.85,.85)]
    def trap(x,y,rz):
        with at(*G(x,y,.75),rz=rz): [beam((-a*1.0,-b*1.0,-.75),(a*1.0,b*1.0,.75),.2,.2,m['rust'],.02) for a,b in((.8,.2),(-.6,.6),(-.1,-.9))]
    for x,y,r in () if shot=='line' or L['sty']['k']=='clean' else ((9,2.4,0),(12,3.6,1),(15.3,3.0,2),(18,4.6,.4),(6.2,3.6,1.4)): trap(x,y,r)
    for i in range(60 if step>=1 else 0):
        x,y=rnd.uniform(-40,40),rnd.uniform(-4,40); 
        if height(x,y)>-.2: sph(rnd.uniform(.08,.45),*G(x,y),m['stone'],(1.2,1,.6),rz=rnd.random()*6)
    if step>=1:
        gm=mat('reeds',C[7],0,.9,0,0)
        def tuft(bm):
            for _ in range(60): a=rnd.random()*6.28; u=rnd.random()*.3; hh=.3+rnd.random()*.6; x,y=u*math.cos(a),u*math.sin(a); bm.faces.new([bm.verts.new(q) for q in((x-.012,y,0),(x+.012,y,0),(x*1.9,y*1.9,hh))])
        me=bm2(tuft); me.materials.append(gm)
        for i in range(L['tufts']):
            x=rnd.uniform(-45,45); y=rnd.uniform(-5,34); hh=height(x,y)
            if hh<-.55 or (shot=='line' and -8<x<9 and y<7) or noise.noise(V((x*.16,y*.16,9)))<.05: continue
            o=D.objects.new('g',me); o.location=(x,y,hh-.03); s=rnd.uniform(.5,1.1)*L['tuft']; o.scale=(s,s,s); o.rotation_euler=(0,0,rnd.random()*6); bpy.context.scene.collection.objects.link(o)
    # ---- the armies
    def put(fn,x,y,rz,s=1,dz=0,tilt=0):
        with at(*G(x,y,dz),rz=rz,ry=tilt,s=s):
            n0=set(D.objects); fn(m); warp([o for o in D.objects if o not in n0],ST[-1].copy(),*L['warp'])
    if shot=='line':
        put(U.landship,-9.8,11.5,-.75); put(lambda m:U.foreman(m),1.2,4.6,-.78); put(U.skimmer,9.9,8.4,-2.2,dz=.15); put(U.heron,11.2,17.5,-2.2)
        for f_,g_,x,y,po,rz in(('guard','steam',-7.6,1.2,'guard',-1.1),('guard','steam',-8.9,2.3,'aim',-1.0),('bloc','rifle',-4.3,.2,'ready',-1.25),('bloc','rifle',-2.9,-.5,'kneel',-1.05),('bloc','rifle',-5.5,1.4,'run',-1.0),('union','arc',4.6,.6,'ready',-1.9),('union','arc',5.9,1.0,'kneel',-2.1)):
            with at(*G(x,y)): man(f_,po,m,g_,rz=rz)
    else:
        put(U.foreman,-10.5,2.6,-.18); put(lambda m:U.foreman(m,'12'),-18.5,8.0,-.12); put(U.quad,-3.0,9.5,-.1)
        for i,(x,y,po) in enumerate(((-4.6,.9,'kneel'),(-3.4,2.0,'aim'),(-5.6,3.2,'run'),(-2.4,.4,'kneel'),(-6.6,4.6,'run'),(-13.8,-.6,'run'),(-15.3,.6,'run'))):
            with at(*G(x,y)): man('bloc',po,m,'rifle',rz=-.05+.1*(i%3),officer=i==2)
        put(U.heron,17,9.0,pi+.35); put(U.skimmer,24.5,3.8,pi+.1,dz=.15); put(U.skimmer,27,13.5,pi+.3,dz=.15)
        for i,(x,y,po) in enumerate(((13.6,6.5,'aim'),(14.8,5.4,'kneel'),(20.5,4.4,'run'),(21.6,6.0,'run'))):
            with at(*G(x,y)): man('union',po,m,'arc',rz=pi+.1*i,officer=i==0)

    # ---- light and air
    if step<2: sun(4.4,-80,21,.2,(1,.88,.7)); world((.42,.48,.58),.55 if step else .6)
    else: 
        sun(L['sun'][0],L['sun'][1] if shot!='line' else L['sun'][1]+25,L['sun'][2],1.6,L['sun'][3]); wd=world((1,1,1),1); k=N(wd); geo=k.a('TexCoord').outputs['Generated']; zz=k.a('SeparateXYZ',{0:geo}); up=k.ramp(zz.outputs[2],-.02,.55)
        sky=k.mix(up,srgb(L['sky'][0]),srgb(L['sky'][1])); cl=k.a('Mapping',{'Vector':geo,'Scale':(1.2,1.2,4.5)}).outputs[0]; cn=k.a('TexNoise',{'Vector':cl,'Scale':2.2,'Detail':8.,'Roughness':.6}).outputs[0]
        sky=k.mix(k.math('MULTIPLY',k.ramp(cn,.48,.7),.8),sky,srgb(L['sky'][2])); k.l.new(sky,k.n['Background'].inputs[0]); k.n['Background'].inputs[1].default_value=L['sky'][3]
    if step>=4:
        v=D.materials.new('air'); v.use_nodes=True; k=N(v); o=k.n['Material Output']; k.n.remove(k.n['Principled BSDF']); pos=k.a('NewGeometry').outputs['Position']; z=k.a('SeparateXYZ',{0:pos}).outputs[2]
        n=k.a('TexNoise',{'Vector':pos,'Scale':.07,'Detail':3.}).outputs[0]; low=k.math('POWER',k.ramp(z,9.,-1.),2.2); d=k.math('ADD',L['fog'][0],k.math('MULTIPLY',k.math('MULTIPLY',low,k.ramp(n,.35,.75)),L['fog'][1]))
        vs=k.a('VolumeScatter',{'Color':srgb(L['fog'][2]),'Density':d,'Anisotropy':.45}); k.l.new(vs.outputs[0],o.inputs[1]); box(190,150,34,0,40,14,v,0)
    if shot!='line': effects(m,G,rnd,L.get('works',1))
    if L.get('extra'): L['extra'](m,G)
    if shot=='battle': cam((-3.5,-25.5,9.2),(2.2,7,2.6),28)
    elif shot=='line': cam((-.6,-12.6,2.9),(.5,4.6,2.2),34)
    else: cam((1,-24,32),(1,4.6,0),36)
    s=bpy.context.scene; s.cycles.volume_biased=True; s.cycles.volume_step_rate=2.5; s.cycles.volume_max_steps=64; s.cycles.volume_bounces=1; s.render.film_transparent=False
    render(out,w,h,spp,0 if step<2 else 5,exp=L['exp'],look=L['look'])
def puffs(pts,dens,col,emit=0,seed=0,scale=.8):
    v=D.materials.new('smk'); v.use_nodes=True; k=N(v); o=k.n['Material Output']; k.n.remove(k.n['Principled BSDF']); pos=k.a('NewGeometry').outputs['Position']; t=k.a('TexCoord').outputs['Object']
    n=k.a('TexNoise',{'Vector':pos,'Scale':scale,'Detail':6.,'Roughness':.65,'Distortion':.8}).outputs[0]; r=k.a('VectorMath',{0:t},operation='LENGTH').outputs['Value']; e=k.math('SUBTRACT',k.ramp(r,1.,.1),k.math('MULTIPLY',k.ramp(n,.72,.32),.95),True)
    pv=k.a('VolumePrincipled',{'Color':srgb(col),'Density':k.math('MULTIPLY',e,dens),'Anisotropy':.2})
    if emit: k.l.new(k.math('MULTIPLY',e,emit),pv.inputs['Emission Strength']); k.l.new(k.mix(k.ramp(e,.1,.7),srgb('#ff2600'),srgb('#ff9a28')),pv.inputs['Emission Color'])
    k.l.new(pv.outputs[0],o.inputs[1])
    for x,y,z,r in pts: 
        with at(x,y,z,s=r): box(2,2,2,mt=v,b=0)
def effects(m,G,rnd,works=1):
    def pt(e,p,col,r=.3): l=D.lights.new('p','POINT'); l.energy=e; l.color=col; l.shadow_soft_size=r; o=D.objects.new('p',l); o.location=p; bpy.context.scene.collection.objects.link(o)
    # burning works, with a leaning column of smoke
    if works: puffs([(-1+q*1.5,25+q*.4,5+2.9*q,3.0+1.0*q) for q in range(7)],2.2,'#3a3431',scale=.42); puffs([(-1,23,2.2,2.7),(3.6,24,2.6,2.8)],.5,'#5a3a2a',14,scale=.9); pt(9000,(-1,22.5,3),(1,.42,.12),1.2); pt(7000,(4,23,4),(1,.42,.12),1.2)
    # the tank fires
    a=-.18-.22; tx,ty,tz=G(-10.5,2.6); mx,my,mz=tx+3.9*math.cos(a),ty+3.9*math.sin(a),tz+2.0
    fl=mat('flash','#ffb45a',emit=40)
    puffs([(mx+.55*math.cos(a),my+.55*math.sin(a),mz,.95)],.3,'#ff9040',55,scale=2.2); puffs([(mx+1.6,my-.6,mz+.1,1.5),(mx+.3,my-1.1,mz-.4,1.2),(mx+.2,my+.9,mz-.2,1.2)],1.1,'#a89a88',scale=1.1); pt(3200,(mx+.7,my-.3,mz),(1,.6,.25),.25)
    # arcs from the walker
    ar=mat('arc','#7dffe0',emit=45); hx,hy,hz=G(17,9.0,7.5)
    for tgt,sd in(((5.0,3.4,.6),1),((9.0,2.4,1.2),2),((-2.6,1.2,.9),3)):
        r=random.Random(sd); p0,p1=V((hx,hy,hz)),V(tgt); n=16; P_=[p0.lerp(p1,i/n)+V((r.uniform(-1,1),r.uniform(-1,1),r.uniform(-1,1)))*(.42*math.sin(pi*i/n))+V((0,0,1.1*math.sin(pi*i/n))) for i in range(n+1)]
        tube(P_,.024,ar,smooth=False)
        for _ in range(4): i=r.randrange(3,n-1); q=[P_[i]]; [q.append(q[-1]+V((r.uniform(-.6,.3),r.uniform(-.5,.5),r.uniform(-.6,.1)))) for _ in range(4)]; tube(q,.014,ar,smooth=False)
        pt(420,tgt,(.4,1,.85),.15); 
        for _ in range(26): d=V((r.gauss(0,1),r.gauss(0,1),abs(r.gauss(0,1)))).normalized(); a0=V(tgt)+d*r.uniform(.2,1.2); tube([a0,a0+d*r.uniform(.08,.3)],.01,fl,smooth=False)
    pt(1500,(hx,hy,hz),(.4,1,.85),.4)
    for _ in range(170 if works else 0): x,y,z=rnd.gauss(3,6),rnd.uniform(8,24),rnd.uniform(1,13); sph(rnd.uniform(.012,.028),x,y,z,fl)
    # shell burst in the river: a thrown column of water
    if works: puffs([(7.0,-6.3,.6,1.5),(7.1,-6.2,2.3,1.35),(7.2,-6.1,3.7,1.0)],2.6,'#dfe3e2',scale=1.7)
    for x,y in((-13.3,3.2),(-21.3,8.3),(-5.6,9.7)): puffs([(G(x,y)[0]-.4*q,G(x,y)[1]+.1*q,G(x,y)[2]+2.6+.75*q,.5+.25*q) for q in range(4)],1.0,'#2b2724',scale=1.3)
def wreck(m,G):
    """something enormous, half buried and a long way off"""
    h=mat('hull','#7d6a58',.2,.7,0,0,scale=9); 
    with at(26,150,-9,ry=-.2,rz=.35): [ring(46,5-.8*i,0,9*i,0,h,'y',seg=128) for i in(0,1,2)]; [box(3,34,14,46*math.cos(a),9,46*math.sin(a),h,.4,ry=-a) for a in[.2+i*.42 for i in range(8)]]
    with at(-62,140,0,ry=.12): prism([(-46,-4),(-40,15),(-6,24),(30,19),(48,3),(48,-4)],20,mt=h,b=.6); box(9,9,34,-18,0,28,h,.5,taper=.7)
LOOKS=dict(
 grit=dict(sty=dict(k='real',sat=.66,val=.92,dirt=2.1,wear=1.25,head=.93,gun=.95,hand=.92,body=.9,man=(1,1,1)),warp=(1.10,.92,-.07,.72),col=['#2b231a','#5a4c3a','#33341f','#66603f','#211c16','#141a17','#9a998c','#726b45','#6d4538','#463029'],grass=.60,tufts=900,tuft=1.,
   sun=(3.6,-72,24,(1,.86,.7)),sky=('#c9c6bd','#75818c','#dad7cf',.95),fog=(.0024,.020,'#dfe0dc'),exp=.6,look='AgX - Medium High Contrast'),
 paint=dict(sty=dict(k='paint',sat=1.6,val=1.3,dirt=1,wear=1,head=1.5,gun=1.5,hand=1.9,body=1.2,man=(1.2,1.2,1.)),warp=(.78,1.10,.19,1.75),col=['#6a4326','#a8743f','#3f6a2a','#8fb03f','#3a2a2a','#12454f','#d8f2ea','#b9c24a','#b5603c','#7c3a2e'],grass=.49,tufts=1100,tuft=1.35,
   sun=(6.6,-62,32,(1,.84,.58)),brick=.62,mortar=.035,leaf=('#d8892a','#c9582a','#e0b03a'),sky=('#8fd0ee','#2f74c8','#ffffff',1.0),fog=(.0006,.004,'#dfeeff'),exp=.25,look='AgX - Punchy'),
 clean=dict(sty=dict(k='clean',sat=1.05,val=1.0,dirt=1,wear=1,head=.94,gun=1.,hand=.95,body=.88,man=(1,1,1.03)),warp=(1.28,.80,-.05,.8),col=['#8a5a38','#c08a58','#a06c44','#c99562','#5a3c2a','#1c3038','#d9c9ae','#a08050','#8d6048','#6b4636'],grass=.62,tufts=60,tuft=.8,extra=wreck,water=0,works=0,
   sun=(7.2,-84,13,(1,.62,.34)),sky=('#ffbe7a','#2f5f78','#ffd9ae',.85),fog=(.0028,.012,'#ffd2a2'),exp=.2,look='AgX - Medium High Contrast'),
 blend=dict(sty=dict(k='real',sat=1.35,val=1.22,dirt=.7,wear=1.4,head=1.22,gun=1.28,hand=1.4,body=1.06,man=(1.05,1.05,1)),warp=(.90,1.05,.10,1.36),col=['#4a3322','#86643f','#3f5a2a','#8f9a42','#2c211a','#0f343b','#c9d4c8','#a09a4c','#8f4f38','#5b3429'],grass=.55,tufts=900,tuft=1.1,
   sun=(7.4,-72,21,(1,.74,.46)),sky=('#ffcb8e','#2a6c9c','#ffe6cc',.95),fog=(.0013,.012,'#ffe2c4'),exp=.32,look='AgX - Medium High Contrast'))
if __name__=='__main__':
    a,b,q,spp=sys.argv[1:5]; q=float(q); scene(LOOKS[a],b,int(1600*q),int(900*q),int(spp),f'/tmp/claude-0/s/789531303559/scratchpad/sty/final/{a}_{b}.png')
