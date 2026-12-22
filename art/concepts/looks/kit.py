import bpy,bmesh,math,random
from mathutils import Vector as V,Matrix as M,Euler,noise
from contextlib import contextmanager
pi=math.pi
D=bpy.data
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    MATS.clear(); global ST; ST[:]=[M()]
STY=dict(k='real',sat=1.,val=1.,dirt=1.,wear=1.,head=1.,gun=1.,hand=1.,body=1.,man=(1,1,1),warp=None,fat=1.)
import colorsys
def tone(h,sat,val):
    h=h.lstrip('#'); r,g,b=(int(h[i:i+2],16)/255 for i in(0,2,4)); a,s_,v=colorsys.rgb_to_hsv(r,g,b); r,g,b=colorsys.hsv_to_rgb(a,min(1,s_*sat),min(1,v*val)); return '#%02x%02x%02x'%tuple(round(q*255) for q in(r,g,b))
ST=[M()]; MATS={}; PLAIN=[False]
@contextmanager
def at(x=0,y=0,z=0,rx=0,ry=0,rz=0,s=1):
    sc=M.Diagonal((s,s,s,1)) if not isinstance(s,tuple) else M.Diagonal((*s,1))
    ST.append(ST[-1]@M.Translation((x,y,z))@Euler((rx,ry,rz)).to_matrix().to_4x4()@sc)
    try: yield
    finally: ST.pop()
def srgb(h):
    h=h.lstrip('#'); f=lambda c:c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
    return tuple(f(int(h[i:i+2],16)/255) for i in(0,2,4))+(1,)
class N:
    def __init__(s,mat): s.t=mat.node_tree; s.n=s.t.nodes; s.l=s.t.links
    def a(s,ty,inp={},**kw):
        x=s.n.new('ShaderNode'+ty)
        for k,v in kw.items(): setattr(x,k,v)
        for k,v in inp.items():
            if isinstance(v,bpy.types.NodeSocket): s.l.new(v,x.inputs[k])
            else: x.inputs[k].default_value=v
        return x
    def math(s,op,a,b=0.,c=False): return s.a('Math',{0:a,1:b},operation=op,use_clamp=c).outputs[0]
    def ramp(s,f,p0,p1): return s.a('MapRange',{0:f,1:p0,2:p1}).outputs[0]
    def mix(s,f,a,b): 
        x=s.a('Mix',data_type='RGBA'); 
        for i,v in((0,f),(6,a),(7,b)):
            if isinstance(v,bpy.types.NodeSocket): s.l.new(v,x.inputs[i])
            else: x.inputs[i].default_value=v
        return x.outputs[2]
def mat(name,col,metal=0.,rough=.55,wear=0.,dirt=.35,bump=0.,scale=1.,emit=0,wearcol='#8d8a84',coat=0,cloth=False,bare=None,dust='#5b4c39'):
    """Painted surface: colour variation, chipped edges showing metal, dust low down and in corners."""
    if name in MATS: return MATS[name]
    if not emit: col=tone(col,STY['sat'],STY['val'])
    dirt*=STY['dirt']; wear=min(1.,wear*STY['wear'])
    m=D.materials.new(name); m.use_nodes=True; k=N(m); p=k.n['Principled BSDF']; c=srgb(col)
    MATS[name]=m; m.diffuse_color=c
    if emit:
        p.inputs['Base Color'].default_value=c; p.inputs['Emission Color'].default_value=c; p.inputs['Emission Strength'].default_value=emit; return m
    p.inputs['Metallic'].default_value=metal; p.inputs['Roughness'].default_value=rough
    if PLAIN[0]: p.inputs['Base Color'].default_value=c; return m
    if STY['k'] in('paint','clean'): return styled(k,p,m,c,metal,rough,coat,cloth,scale,STY['k'],name)
    g=k.a('NewGeometry'); pos=g.outputs['Position']
    n1=k.a('TexNoise',{'Vector':pos,'Scale':2.2/scale,'Detail':6.,'Roughness':.65}).outputs[0]
    n2=k.a('TexNoise',{'Vector':pos,'Scale':19/scale,'Detail':5.,'Roughness':.7}).outputs[0]
    dark=tuple(x*.62 for x in c[:3])+(1,); lite=tuple(min(1,x*1.28+.008) for x in c[:3])+(1,)
    colr=k.mix(k.ramp(n1,.3,.7),dark,lite); r=k.math('ADD',rough-.12,k.math('MULTIPLY',n2,.24)); met=metal
    if dirt:
        ao=k.a('AmbientOcclusion',{'Distance':.35*scale},samples=4).outputs['AO']
        occ=k.math('MULTIPLY',k.ramp(ao,.95,.35),k.ramp(n2,.25,.6))
        z=k.a('SeparateXYZ',{0:pos}).outputs[2]
        low=k.math('MULTIPLY',k.ramp(z,1.3*scale,0.),k.ramp(n1,.35,.62))
        up=k.math('MULTIPLY',k.ramp(k.a('SeparateXYZ',{0:g.outputs['Normal']}).outputs[2],.6,1.),k.ramp(n1,.45,.8))
        f=k.math('MULTIPLY',k.math('MAXIMUM',low,k.math('MULTIPLY',up,.5)),dirt*1.3,True)
        colr=k.mix(k.math('MULTIPLY',occ,.75*min(1,dirt*2)),colr,tuple(x*.22 for x in c[:3])+(1,))
        colr=k.mix(f,colr,srgb(dust)); r=k.math('ADD',r,k.math('MULTIPLY',f,.35),True)
    if wear:
        bv=k.a('Bevel',{'Radius':.035*scale},samples=6).outputs[0]
        d=k.a('VectorMath',{0:bv,1:g.outputs['Normal']},operation='DOT_PRODUCT').outputs['Value']
        e=k.ramp(d,.992,.90); e=k.math('MULTIPLY',e,k.ramp(n2,.62-.28*wear,.70-.2*wear),True)
        colr=k.mix(e,colr,srgb(wearcol)); met=k.math('MAXIMUM',metal,k.math('MULTIPLY',e,.85)); r=k.math('SUBTRACT',r,k.math('MULTIPLY',e,.2))
        k.l.new(met,p.inputs['Metallic'])
        streak=k.a('Mapping',{'Vector':pos,'Scale':(7/scale,7/scale,.5/scale)}).outputs[0]
        st=k.a('TexNoise',{'Vector':streak,'Scale':1.,'Detail':3.}).outputs[0]
        colr=k.mix(k.math('MULTIPLY',k.ramp(st,.6,.78),.45*wear),colr,srgb('#3a2416'))
    k.l.new(colr,p.inputs['Base Color']); k.l.new(r,p.inputs['Roughness'])
    if coat: p.inputs['Coat Weight'].default_value=coat; p.inputs['Coat Roughness'].default_value=.12
    if cloth: p.inputs['Sheen Weight'].default_value=.35
    b=bump or .06
    h=k.a('TexNoise',{'Vector':pos,'Scale':(3.4 if cloth else 60)/scale,'Detail':4.}).outputs[0]
    bp=k.a('Bump',{'Height':h,'Strength':.8 if cloth else b*3,'Distance':(.05 if cloth else .012)*scale})
    k.l.new(bp.outputs[0],p.inputs['Normal'])
    return m
def styled(k,p,m,c,metal,rough,coat,cloth,scale,kind,name):
    g=k.a('NewGeometry'); pos=g.outputs['Position']; nz=k.a('SeparateXYZ',{0:g.outputs['Normal']}).outputs[2]
    mul=lambda f,add=(0,0,0):tuple(min(1,max(0,x*f+a)) for x,a in zip(c[:3],add))+(1,)
    bv=k.a('Bevel',{'Radius':(.05 if kind=='paint' else .02)*scale},samples=6).outputs[0]
    e=k.ramp(k.a('VectorMath',{0:bv,1:g.outputs['Normal']},operation='DOT_PRODUCT').outputs['Value'],.995,.93)
    ao=k.a('AmbientOcclusion',{'Distance':.5*scale},samples=6).outputs['AO']
    if kind=='paint':
        # brushwork: broad flat strokes, light from above and cool underneath, a bright line on every edge
        w=k.a('TexNoise',{'Vector':pos,'Scale':1.6/scale,'Detail':2.}).outputs[1]; v=k.a('VectorMath',{0:pos,1:k.a('VectorMath',{0:w,'Scale':.35*scale},operation='SCALE').outputs[0]},operation='ADD').outputs[0]
        st=k.a('Mapping',{'Vector':v,'Scale':(2.2/scale,2.2/scale,5./scale)}).outputs[0]; br=k.a('TexVoronoi',{'Vector':st,'Scale':1.},feature='SMOOTH_F1').outputs[1]; bw=k.a('RGBToBW',{0:br}).outputs[0]
        up=k.ramp(nz,-.7,.9); base=k.mix(up,mul(.42,(.004,.0,.03)),mul(1.25,(.03,.02,.0))); base=k.mix(k.math('MULTIPLY',k.ramp(bw,.3,.7),.42),base,mul(1.5,(.02,.015,0)))
        base=k.mix(k.math('MULTIPLY',k.ramp(ao,.85,.3),.75),base,mul(.16,(.004,.0,.02))); base=k.mix(k.math('MULTIPLY',e,.75),base,mul(1.9,(.13,.11,.07)))
        r=max(.42,rough); met=metal*.55
    else:
        # hard surface: flat colour, big panels with thin gaps, a few painted in the accent
        vo=k.a('TexVoronoi',{'Vector':pos,'Scale':.75/scale},distance='CHEBYCHEV',feature='F1'); cell=k.a('SeparateColor',{0:vo.outputs[1]}); f2=k.a('TexVoronoi',{'Vector':pos,'Scale':.75/scale},distance='CHEBYCHEV',feature='F2')
        gap=k.ramp(k.math('SUBTRACT',f2.outputs[0],vo.outputs[0]),.022,.008); base=k.mix(cell.outputs[0],mul(.55),mul(1.3))
        big=name in('olive','pearl','blue','ucoat'); acc=srgb({'olive':'#d9a514','pearl':'#5b2f92','blue':'#e2d3ae'}.get(name,'#ffffff'))
        if big and name!='ucoat': base=k.mix(k.ramp(cell.outputs[1],.72,.73),base,acc)
        if big or name in('old','navy','aub','rust'): base=k.mix(k.math('MULTIPLY',gap,.85),base,mul(.12))
        base=k.mix(k.math('MULTIPLY',k.ramp(ao,.7,.2),.5),base,mul(.25)); base=k.mix(k.math('MULTIPLY',e,.3),base,mul(1.5,(.1,.1,.1)))
        n=k.a('TexNoise',{'Vector':k.a('Mapping',{'Vector':pos,'Scale':(1.,1.,.25)}).outputs[0],'Scale':3./scale,'Detail':5.}).outputs[0]; base=k.mix(k.math('MULTIPLY',k.ramp(n,.5,.75),.22),base,srgb('#6f5a44'))
        r=rough*.75+.05; met=metal
    k.l.new(base,p.inputs['Base Color']); p.inputs['Roughness'].default_value=r; p.inputs['Metallic'].default_value=met
    if coat: p.inputs['Coat Weight'].default_value=coat*(.3 if kind=='paint' else 1); p.inputs['Coat Roughness'].default_value=.15
    return m
def obj(me,mt,smooth=True,bev=0,angle=35):
    o=D.objects.new('o',me); o.matrix_world=ST[-1]; bpy.context.scene.collection.objects.link(o)
    if mt: me.materials.append(mt) if not me.materials else None
    if smooth: me.shade_smooth()
    if bev:
        b=o.modifiers.new('b','BEVEL'); b.width=bev; b.segments=3; b.limit_method='ANGLE'; b.angle_limit=math.radians(angle); b.harden_normals=True
    elif smooth and hasattr(me,'set_sharp_from_angle'): me.set_sharp_from_angle(angle=math.radians(40))
    return o
def bm2(f):
    bm=bmesh.new(); f(bm); me=D.meshes.new('m'); bmesh.ops.recalc_face_normals(bm,faces=bm.faces); bm.to_mesh(me); bm.free(); return me
def box(w,d,h,x=0,y=0,z=0,mt=None,b=.02,rx=0,ry=0,rz=0,taper=1.,tx=None):
    """size along x,y,z, centred; taper shrinks the top"""
    def f(bm):
        r=bmesh.ops.create_cube(bm,size=1)
        for v in r['verts']:
            t=(taper if v.co.z>0 else 1); t2=((tx if tx is not None else taper) if v.co.z>0 else 1); v.co=V((v.co.x*w*t2,v.co.y*d*t,v.co.z*h))
    with at(x,y,z,rx,ry,rz): return obj(bm2(f),mt,bev=min(b,.45*min(w,d,h)))
def lathe(pts,x=0,y=0,z=0,mt=None,axis='z',seg=48,rx=0,ry=0,rz=0,b=0,sy=1.,ang=2*pi):
    """profile of (radius, along); axis x,y or z"""
    def f(bm):
        rings=[]
        full=abs(ang-2*pi)<1e-6; n=seg if full else seg+1
        for r,h in pts:
            if r<1e-5: rings.append([bm.verts.new((0,0,h))]); continue
            rings.append([bm.verts.new((r*math.cos(ang*i/seg),r*sy*math.sin(ang*i/seg),h)) for i in range(n)])
        for a,c in zip(rings,rings[1:]):
            for i in range(seg):
                j=(i+1)%n
                q=[a[i%len(a)],a[j%len(a)],c[j%len(c)],c[i%len(c)]]; u=[]
                [u.append(v) for v in q if v not in u]
                if len(u)>2:
                    try: bm.faces.new(u)
                    except ValueError: pass
        hollow=len(pts)>3 and abs(pts[0][0]-pts[-1][0])<1e-6 and pts[0][0]>0 and max(p[0] for p in pts)>pts[0][0]*1.001 and full
        if hollow:
            a,c=rings[-1],rings[0]
            for i in range(seg): bm.faces.new((a[i],a[(i+1)%n],c[(i+1)%n],c[i]))
        else:
            for r in(rings[0],rings[-1]):
                if len(r)>2 and full: bm.faces.new(r)
    e={'z':(0,0,0),'x':(0,pi/2,0),'y':(-pi/2,0,0)}[axis]
    with at(x,y,z,rx,ry,rz):
        with at(rx=e[0],ry=e[1]):
            o=obj(bm2(f),mt,bev=b)
            if len(pts)>1 and abs(pts[-1][1]-pts[0][1])>.7 and max(p[0] for p in pts)<.42 and axis=='x': o['barrel']=1
            return o
def cyl(r,h,x=0,y=0,z=0,mt=None,axis='z',r2=None,b=.012,seg=48,**k):
    return lathe([(r,-h/2),(r if r2 is None else r2,h/2)],x,y,z,mt,axis,seg,b=min(b,h*.4,r*.4),**k)
def ring(R,r,x=0,y=0,z=0,mt=None,axis='z',seg=48,**k):
    def f(bm):
        g=[[bm.verts.new(((R+r*math.cos(b*pi/6))*math.cos(2*pi*a/seg),(R+r*math.cos(b*pi/6))*math.sin(2*pi*a/seg),r*math.sin(b*pi/6))) for b in range(12)] for a in range(seg)]
        for a in range(seg):
            for b in range(12): bm.faces.new((g[a][b],g[(a+1)%seg][b],g[(a+1)%seg][(b+1)%12],g[a][(b+1)%12]))
    e={'z':(0,0,0),'x':(0,pi/2,0),'y':(-pi/2,0,0)}[axis]
    with at(x,y,z,**k):
        with at(rx=e[0],ry=e[1]): return obj(bm2(f),mt)
def sph(r,x=0,y=0,z=0,mt=None,s=(1,1,1),**k):
    with at(x,y,z,s=s,**k): return obj(bm2(lambda bm:bmesh.ops.create_uvsphere(bm,u_segments=32,v_segments=20,radius=r)),mt)
def prism(pts,d,x=0,y=0,z=0,mt=None,b=.03,plane='xz',**k):
    """polygon pts extruded by d, centred; plane xz (side view) or xy (plan view)"""
    def f(bm):
        mk=(lambda p,s:(p[0],s*d/2,p[1])) if plane=='xz' else (lambda p,s:(p[0],p[1],s*d/2)) if plane=='xy' else (lambda p,s:(s*d/2,p[0],p[1]))
        a=[bm.verts.new(mk(p,-1)) for p in pts]; c=[bm.verts.new(mk(p,1)) for p in pts]
        bm.faces.new(a); bm.faces.new(c[::-1])
        for i in range(len(pts)): j=(i+1)%len(pts); bm.faces.new((a[j],a[i],c[i],c[j]))
    with at(x,y,z,**k): return obj(bm2(f),mt,bev=b)
def loft(secs,mt=None,b=.02,sub=0):
    """secs: list of (x,[(y,z)...]) with equal counts"""
    def f(bm):
        r=[[bm.verts.new((x,p[0],p[1])) for p in ps] for x,ps in secs]; n=len(r[0])
        for a,c in zip(r,r[1:]):
            for i in range(n): bm.faces.new((a[i],a[(i+1)%n],c[(i+1)%n],c[i]))
        bm.faces.new(r[0]); bm.faces.new(r[-1])
    o=obj(bm2(f),mt,bev=0 if sub else b)
    if sub: q=o.modifiers.new('s','SUBSURF'); q.levels=q.render_levels=sub
    return o
def tube(pts,r,mt=None,res=8,cyc=False,smooth=True):
    c=D.curves.new('c','CURVE'); c.dimensions='3D'; c.bevel_depth=r; c.bevel_resolution=4; c.resolution_u=res; c.use_fill_caps=True
    if smooth and len(pts)>2:
        s=c.splines.new('NURBS'); s.points.add(len(pts)-1); s.order_u=3; s.use_endpoint_u=True
    else: s=c.splines.new('POLY'); s.points.add(len(pts)-1)
    for p,q in zip(s.points,pts): p.co=(*q,1)
    s.use_cyclic_u=cyc; o=D.objects.new('t',c); o.matrix_world=ST[-1]; c.materials.append(mt); bpy.context.scene.collection.objects.link(o); return o
_rv={}
def rivets(p0,p1,n,mt,r=.03):
    k=(mt.name,r)
    p0,p1=V(p0),V(p1)
    for i in range(n):
        p=p0.lerp(p1,i/max(1,n-1))
        with at(*p):
            if k in _rv and _rv[k].name in D.meshes: o=D.objects.new('r',_rv[k]); o.matrix_world=ST[-1]; bpy.context.scene.collection.objects.link(o)
            else: _rv[k]=obj(bm2(lambda bm:bmesh.ops.create_icosphere(bm,subdivisions=2,radius=r)),mt).data
def track(loop,w,y,mt,pitch=.17,t=.07):
    """tank track: links laid round a closed side-view path of (x,z)"""
    P=[V((a[0],a[1])) for a in loop]
    for _ in range(3): P=[q for i in range(len(P)) for q in(P[i].lerp(P[(i+1)%len(P)],.25),P[i].lerp(P[(i+1)%len(P)],.75))]
    L=[(P[(i+1)%len(P)]-P[i]).length for i in range(len(P))]; T=sum(L); n=round(T/pitch); st=T/n; i=0; acc=0; me=None
    for k in range(n):
        d=k*st
        while acc+L[i]<d: acc+=L[i]; i+=1
        q=P[i].lerp(P[(i+1)%len(P)],(d-acc)/L[i]); dr=P[(i+1)%len(P)]-P[i]; a=math.atan2(dr.y,dr.x)
        with at(q.x,y,q.y,ry=-a):
            if me: 
                for m_ in me: o=D.objects.new('l',m_.data); o.matrix_world=ST[-1]@m_[ 'loc'] if False else ST[-1]@M(OFF[m_.name]); bpy.context.scene.collection.objects.link(o); [setattr(o.modifiers.new('b','BEVEL'),a_,v_) for a_,v_ in(('width',.012),)]
            else:
                b0=ST[-1].inverted(); me=[box(st*.9,w,t*.6,mt=mt,b=.012),box(st*.3,w*.94,t*1.5,mt=mt,b=.012)]
                for m_ in me: OFF[m_.name]=[list(r) for r in b0@m_.matrix_world]
OFF={}
def wheel(r,w,x,y,z,tyre,hub,n=6,rim=None):
    lathe([(r*.62,-w/2),(r*.94,-w/2),(r,-w*.3),(r,w*.3),(r*.94,w/2),(r*.62,w/2)],x,y,z,tyre,'y',seg=40,b=.008)
    s=1 if y>=0 else -1
    lathe([(0,.3*w),(r*.2,.3*w),(r*.25,.1*w),(r*.58,.02*w),(r*.66,.42*w),(r*.66,-.42*w),(0,-.42*w)],x,y,z,hub,'y',seg=40,**({} if s>0 else {'rz':pi}))
    for i in range(n): a=2*pi*i/n; sph(r*.05,x+math.cos(a)*r*.4,y+s*w*.1,z+math.sin(a)*r*.4,hub)
def blob(parts,mt,vox=.016,sm=6):
    """soft organic body: capsules (p0,r0,p1,r1) fused together, like sculpted putty"""
    bm=bmesh.new(); q_=STY['body']
    for p0,r0,p1,r1 in parts:
        r0*=q_; r1*=q_
        p0,p1=V(p0),V(p1); n=5
        for i in range(n+1):
            t=i/n; bmesh.ops.create_icosphere(bm,subdivisions=2,radius=r0+(r1-r0)*t,matrix=M.Translation(p0.lerp(p1,t)))
        d=p1-p0
        if d.length>1e-4: bmesh.ops.create_cone(bm,cap_ends=True,segments=20,radius1=r0,radius2=r1,depth=d.length,matrix=M.Translation((p0+p1)/2)@d.to_track_quat('Z','Y').to_matrix().to_4x4())
    me=D.meshes.new('b'); bm.to_mesh(me); bm.free(); o=obj(me,mt)
    r=o.modifiers.new('r','REMESH'); r.mode='VOXEL'; r.voxel_size=vox; r.use_smooth_shade=True
    s=o.modifiers.new('s','SMOOTH'); s.iterations=sm; s.factor=.5
    return o
def ik(a,c,l1,l2,pole):
    a,c=V(a),V(c); d=c-a; L=min(d.length,(l1+l2)*.999); u=d.normalized(); x=(l1*l1-l2*l2+L*L)/(2*L); h=math.sqrt(max(0,l1*l1-x*x))
    p=V(pole); p=(p-u*p.dot(u)).normalized(); return a+u*x+p*h
# ---- stage
def sun(e,az,el,ang=1.5,col=(1,.93,.82)):
    l=D.lights.new('s','SUN'); l.energy=e; l.angle=math.radians(ang); l.color=col; o=D.objects.new('s',l); bpy.context.scene.collection.objects.link(o)
    o.rotation_euler=(pi/2-math.radians(el),0,math.radians(az)); return o
def area(e,loc,to,size,col=(1,1,1)):
    l=D.lights.new('a','AREA'); l.energy=e; l.size=size; l.color=col; o=D.objects.new('a',l); o.location=loc; o.rotation_euler=(V(to)-V(loc)).to_track_quat('-Z','Y').to_euler(); bpy.context.scene.collection.objects.link(o); return o
def cam(loc,to,lens=70,f=None,focus=None):
    c=D.cameras.new('c'); c.lens=lens; o=D.objects.new('c',c); o.location=loc; o.rotation_euler=(V(to)-V(loc)).to_track_quat('-Z','Y').to_euler(); bpy.context.scene.collection.objects.link(o); bpy.context.scene.camera=o; c.clip_end=2000
    if f: c.dof.use_dof=True; c.dof.aperture_fstop=f; c.dof.focus_distance=(V(focus or to)-V(loc)).length
    return o
def world(col,e=1.):
    w=D.worlds.new('w'); bpy.context.scene.world=w; w.use_nodes=True; b=w.node_tree.nodes['Background']; b.inputs[0].default_value=col if len(col)==4 else(*col,1); b.inputs[1].default_value=e; return w
def render(path,w,h,spp=48,bounce=5,look='AgX - Medium High Contrast',exp=0.):
    s=bpy.context.scene; s.render.engine='CYCLES'; c=s.cycles; c.samples=spp; c.use_denoising=True; c.max_bounces=bounce; c.diffuse_bounces=min(3,bounce); c.use_adaptive_sampling=True; c.adaptive_threshold=.03; c.caustics_reflective=c.caustics_refractive=False; c.sample_clamp_indirect=6
    s.view_settings.view_transform='AgX'; s.view_settings.look=look; s.view_settings.exposure=exp
    s.render.resolution_x=w; s.render.resolution_y=h; s.render.filepath=path; bpy.ops.render.render(write_still=True)

def text(t,size,x,y,z,mt,rx=pi/2,ry=0,rz=0,font=None,d=.004):
    c=D.curves.new('t','FONT'); c.body=t; c.size=size; c.extrude=d; c.align_x='CENTER'; c.align_y='CENTER'
    if font: c.font=D.fonts.load(font)
    with at(x,y,z,rx,ry,rz): o=D.objects.new('t',c); o.matrix_world=ST[-1]
    c.materials.append(mt); bpy.context.scene.collection.objects.link(o); return o
def limb(a,b,r0,r1,mt,seg=32,caps=True):
    a,b=V(a),V(b); d=b-a
    ST.append(ST[-1]@M.Translation(a)@d.to_track_quat('Z','Y').to_matrix().to_4x4()); o=lathe([(r0,0),(r1,d.length)],mt=mt,seg=seg,b=.01); ST.pop(); return o
def beam(a,b,w,d,mt,b_=.02,taper=1.):
    a,b=V(a),V(b); q=b-a
    ST.append(ST[-1]@M.Translation((a+b)/2)@q.to_track_quat('Z','Y').to_matrix().to_4x4()); o=box(w,d,q.length,mt=mt,b=b_,taper=taper); ST.pop(); return o
def warp(objs,F,sx,sz,top,fat):
    '''push a finished vehicle's proportions: length, height, how top-heavy, how thick the guns are'''
    f=lambda p:(lambda k:V((p.x*sx*k,p.y*k,p.z*sz)))(1+top*min(max(p.z,0)/2.6,1.6)); Fi=F.inverted()
    for o in objs:
        W=Fi@o.matrix_world
        if o.type=='MESH' and o.data.users==1:
            Wi=W.inverted()
            if o.get('barrel') and fat!=1:
                for v in o.data.vertices: v.co.x*=fat; v.co.y*=fat
            for v in o.data.vertices: v.co=Wi@f(W@v.co)
        elif o.type=='CURVE' and o.data.splines and len(o.data.splines[0].points):
            Wi=W.inverted()
            for s in o.data.splines:
                for q in s.points: q.co=(*(Wi@f(W@V(q.co[:3]))),1)
        else: p=W.translation; o.matrix_world=F@M.Translation(f(p)-p)@W
def smoke(p,r,n=7,rise=1.6,drift=(-1,.3),seed=1,mt=None):
    pass
