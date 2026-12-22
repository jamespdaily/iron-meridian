from kit import *
def P():
    return dict(
     olive=mat('olive','#5f6737',.1,.55,.85,.6),old=mat('old','#454c2b',.1,.6,.7,.4),soot=mat('soot','#26251f',.3,.6,.35,.5),yel=mat('yel','#e3b913',.05,.55,.8,.45),iron=mat('iron','#46474a',.8,.45,.4,.5),rubber=mat('rubber','#232221',0,.8,0,.3),rust=mat('rust','#6d3a22',.3,.8,.2,.4),steel=mat('steel','#8b8d8f',.95,.32,0,.3),
     coat=mat('coat','#6a6c3d',0,.9,0,.4,scale=.35,cloth=True),trou=mat('trou','#3b3a2c',0,.9,0,.6,scale=.35,cloth=True),lea=mat('lea','#3a2517',0,.55,0,.35,scale=.3,cloth=False),skin=mat('skin','#b98263',0,.55,0,.25,scale=.2),mask=mat('mask','#2a2a26',.1,.5,0,.3,scale=.3),wood=mat('wood','#6b4527',0,.55,.0,.4,scale=.4),helm=mat('helm','#5d6536',.3,.5,.8,.35,scale=.4),gun=mat('gun','#2b2c2f',.85,.38,.6,.2,scale=.3),lamp=mat('lamp','#ff8a1c',emit=2.0),canvas=mat('canvas','#8a7d57',0,.9,0,.5,cloth=True),
     pearl=mat('pearl','#ece4ee',.25,.28,0,.22,coat=.6,dust='#7a6a78'),aub=mat('aub','#43216b',.35,.32,0,.2,coat=.7,dust='#6a5a68'),chrome=mat('chrome','#d5d6e2',1,.14,0,.15),glow=mat('glow','#3dffc4',emit=3.2),dk=mat('dk','#1d1430',.4,.35,0,.2,coat=.4),glass=mat('glass','#160d26',.2,.05,0,0,coat=1),ucoat=mat('ucoat','#4f2a78',0,.7,0,.2,scale=.35,cloth=True),utrou=mat('utrou','#231634',0,.8,0,.3,scale=.35,cloth=True),pinkm=mat('pinkm','#e79cc2',.2,.35,0,.2,coat=.5),
     blue=mat('blue','#1f4d6b',.15,.5,.55,.45,wearcol='#a88a52'),navy=mat('navy','#143349',.2,.5,.5,.45,wearcol='#a88a52'),brass=mat('brass','#c98f33',1,.27,0,.5),copper=mat('copper','#b5653a',1,.3,0,.5),cream=mat('cream','#eadcbc',0,.7,0,.35,cloth=False),mah=mat('mah','#5e3018',0,.38,0,.3,coat=.5),gcoat=mat('gcoat','#1c4560',0,.85,0,.3,scale=.35,cloth=True),gtrou=mat('gtrou','#d8c9a6',0,.85,0,.6,scale=.35,cloth=True),red=mat('red','#d2a546',0,.8,0,.3,scale=.35,cloth=True),hair=mat('hair','#4b2c18',0,.7,0,.1,scale=.2),
     mud=mat('mud','#4c3e2e',0,.95,0,0,bump=.4),stone=mat('stone','#857f73',0,.9,0,.6,bump=.3))
def weapon(kind,m):
    """in its own frame, muzzle along +x; returns (grip, foregrip)"""
    if kind=='rifle':
        prism([(-.42,-.09),(-.42,.03),(-.08,.05),(.02,.045),(.42,.03),(.42,-.02),(.05,-.03),(-.06,-.05),(-.12,-.10),(-.2,-.05)],.055,mt=m['wood'],b=.012); cyl(.017,.95,.33,0,.045,m['gun'],'x'); box(.24,.05,.08,.04,0,.045,m['gun'],.01); box(.07,.035,.13,.1,0,-.07,m['gun'],.008); tube([(.02,-.02,.05),(.02,-.09,.05)],.012,m['gun']); box(.03,.01,.04,.78,0,.075,m['gun'],.003); prism([(.8,.02),(1.05,.028),(1.09,.035),(.8,.045)],.012,mt=m['steel'],b=.003); return(-.1,0,-.06),(.3,0,-.02)
    if kind=='tube':
        lathe([(.075,-.75),(.095,-.72),(.075,-.6),(.07,.55),(.1,.68),(.1,.72),(.06,.72)],mt=m['olive'],axis='x'); box(.2,.05,.12,.05,0,-.1,m['gun'],.01); box(.05,.04,.16,-.02,0,-.16,m['wood'],.01); box(.05,.04,.15,.3,0,-.14,m['wood'],.01); box(.02,.42,.34,.42,0,.06,m['old'],.008); box(.16,.05,.06,.15,.09,.07,m['gun'],.01); lathe([(0,1.12),(.04,1.02),(.085,.88),(.085,.76),(.05,.7)],mt=m['yel'],axis='x'); return(-.02,0,-.17),(.3,0,-.16)
    if kind=='arc':
        lathe([(0,-.42),(.05,-.4),(.075,-.25),(.06,-.05),(.045,.05)],mt=m['pearl'],axis='x'); cyl(.024,.62,.3,0,0,m['chrome'],'x')
        for i in range(5): ring(.068-.006*i,.013,.12+i*.075,0,0,m['glow'] if i%2 else m['chrome'],'x',seg=28)
        sph(.05,.66,0,0,m['glow']); prism([(-.3,.05),(-.36,.2),(-.2,.16),(-.02,.05)],.02,mt=m['aub'],b=.005); box(.045,.035,.14,-.06,0,-.1,m['dk'],.01,ry=.25); return(-.06,0,-.1),(.2,0,-.03)
    if kind=='lance':
        cyl(.02,2.1,.25,0,0,m['chrome'],'x'); lathe([(.02,-.8),(.07,-.7),(.08,-.4),(.03,-.28)],mt=m['aub'],axis='x')
        for i in range(4): ring(.05+.022*i,.012,.72+i*.12,0,0,m['chrome'],'x',seg=28)
        lathe([(.0,1.62),(.05,1.42),(.06,1.3),(.0,1.2)],mt=m['glow'],axis='x')
        for a in(0,2.1,4.2): tube([(1.1,.13*math.cos(a),.13*math.sin(a)),(1.35,.12*math.cos(a),.12*math.sin(a)),(1.6,.035*math.cos(a),.035*math.sin(a))],.011,m['pearl'])
        return(-.12,0,0),(.36,0,0)
    if kind=='steam':
        prism([(-.42,-.1),(-.42,.03),(-.08,.05),(.45,.03),(.45,-.02),(.05,-.03),(-.12,-.1),(-.2,-.05)],.06,mt=m['mah'],b=.014); lathe([(.028,-.02),(.028,.8),(.045,.84),(.045,.9),(.02,.9)],z=.05,mt=m['gun'],axis='x'); cyl(.045,.2,.08,0,.05,m['brass'],'x')
        for q in(.3,.5,.68): ring(.032,.009,q,0,.05,m['brass'],'x',seg=24)
        tube([(-.02,.03,.06),(-.1,.12,-.1),(-.3,.12,-.2)],.013,m['copper']); prism([(.9,.03),(1.22,.045),(1.26,.05),(.9,.06)],.012,mt=m['steel'],b=.003); return(-.1,0,-.06),(.34,0,-.02)
    if kind=='harpoon':
        lathe([(.06,-.5),(.09,-.46),(.09,-.1),(.06,0),(.055,.6),(.085,.66),(.085,.74),(.04,.74)],mt=m['brass'],axis='x'); cyl(.017,.75,1.0,0,0,m['steel'],'x'); lathe([(0,1.62),(.055,1.4),(.02,1.38)],mt=m['steel'],axis='x',seg=8)
        for a in(1,-1): prism([(1.4,0),(1.28,.1*a),(1.44,.03*a)],.015,mt=m['steel'],b=.003)
        cyl(.13,.1,.12,0,-.16,m['mah'],'y'); ring(.11,.022,.12,.0,-.16,m['canvas'],'y'); box(.05,.04,.16,-.16,0,-.14,m['mah'],.01); return(-.16,0,-.14),(.36,0,-.05)
def head(f,m,look=0,officer=False):
    """at the neck, facing +x, about 0.27 tall without the hat"""
    with at(rz=look):
        if f=='bloc':
            sph(.108,.01,0,.13,m['mask'],(1.05,.88,1.15)); lathe([(.05,0),(.06,.02),(.06,.085),(.045,.09)],.09,0,.075,m['gun'],'x',seg=24,ry=.35); 
            for s in(-1,1): cyl(.035,.035,.108,s*.045,.155,m['iron'],'x',seg=20); cyl(.026,.012,.127,s*.045,.155,m['lamp'],'x',seg=20)
            lathe([(0,.165),(.06,.158),(.105,.125),(.13,.07),(.137,.0),(.175,-.035),(.17,-.045),(.12,-.01)],-.005,0,.165,m['helm'],ry=.06,sy=.92); prism([(-.12,0),(-.05,.05),(.1,.03),(.13,0)],.02,z=.315,mt=m['helm'],b=.006)
            if officer: box(.012,.08,.045,.13,0,.25,m['yel'],.005,ry=-.3)
        elif f=='union':
            sph(.12,0,0,.14,m['glass'],(1.02,.9,1.12)); lathe([(0,.15),(.06,.14),(.11,.1),(.132,.03),(.132,-.03)],-.018,0,.165,m['pearl'],ry=-.25,sy=.92); ring(.1,.018,0,0,.035,m['chrome'],seg=32); prism([(-.12,.2),(-.16,.42),(-.02,.37),(.09,.27),(0,.27)],.018,mt=m['aub'] if not officer else m['pinkm'],b=.005); box(.02,.15,.022,.112,0,.15,m['glow'],.008)
            for s in(-1,1): cyl(.035,.03,-.01,s*.115,.13,m['chrome'],'y',seg=20)
        else:
            sph(.1,0,0,.13,m['skin'],(1,.88,1.15)); sph(.022,.1,0,.12,m['skin'],(1,.8,1.2)); blob([((.1,0,.09),.02,(.07,.075,.075),.012),((.1,0,.09),.02,(.07,-.075,.075),.012),((.0,.085,.12),.02,(.02,.08,.04),.02),((.0,-.085,.12),.02,(.02,-.08,.04),.02)],m['hair'],.006,2)
            for s in(-1,1): sph(.013,.088,s*.035,.15,m['mask'])
            lathe([(0,.2),(.025,.185),(.06,.17),(.1,.12),(.122,.05),(.126,0),(.19,-.03),(.185,-.04),(.12,-.01)],-.008,0,.185,m['navy'],ry=.05,sy=.9); lathe([(0,.14),(.012,.1),(.02,.05),(.03,.02),(.02,0)],-.008,0,.375,m['brass'],seg=20); box(.012,.07,.08,.118,0,.225,m['brass'],.008,ry=-.2); ring(.127,.009,-.008,0,.188,m['brass'],sx=1) if False else None
            if officer:
                for i in range(7): tube([(-.05-.02*i,0,.4),(-.12-.02*i,0,.5-.012*i),(-.2-.012*i,0,.42-.03*i)],.02,m['red'])
def man(f,pose,m,gun=None,x=0,y=0,rz=0,look=0,officer=False,seed=0):
    R=random.Random(seed)
    with at(x,y,0,rz=rz,s=STY['man']):
        hip=V((0,0,.93)); lean=.0; fL,fR=V((.2,.14,.07)),V((-.24,-.16,.07)); W=dict(x=.3,y=.0,z=1.42,ry=0,rz=0)
        if pose=='kneel': hip=V((-.05,0,.56)); fL,fR=V((.33,.15,.07)),V((-.42,-.14,.09)); W.update(z=1.08); lean=.1
        if pose=='run': hip=V((0,0,.92)); lean=.32; fL,fR=V((.48,.1,.16)),V((-.55,-.12,.34)); W.update(x=.32,z=1.17,ry=-.35,rz=.55)
        if pose=='ready': W.update(x=.22,z=1.18,ry=.35,rz=.45); fL,fR=V((.12,.17,.07)),V((-.1,-.17,.07))
        if pose=='guard': W.update(x=.2,z=1.2,ry=-1.15,rz=.4,y=-.04); fL,fR=V((.08,.15,.07)),V((-.02,-.15,.07))
        if pose=='shoulder': W.update(x=.2,z=1.6,y=-.18)
        if pose=='shoulderkneel': hip=V((-.05,0,.56)); fL,fR=V((.33,.15,.07)),V((-.42,-.14,.09)); W.update(x=.15,z=1.26,y=-.18)
        c=hip+V((math.sin(lean)*.46,0,math.cos(lean)*.46)); neck=hip+V((math.sin(lean)*.62,0,math.cos(lean)*.635)); fwd=.03
        sL,sR=c+V((.02,.215,.02)),c+V((-.02,-.215,.02))
        with at(W['x']+neck.x*.6,W['y'],W['z'],ry=W['ry'],rz=W['rz'],s=STY['gun']):
            loc=ST[-1].copy(); g,h=weapon(gun,m) if gun else((0,0,0),(.3,0,0))
        inv=ST[-1].inverted(); hR=inv@(loc@V(g)); hL=inv@(loc@V(h))
        eR=ik(sR,hR,.3,.29,(-.2,-.8,-.7)); eL=ik(sL,hL,.3,.29,(.1,.6,-.9))
        lL,lR=hip+V((0,.1,-.03)),hip+V((0,-.1,-.03)); kL=ik(lL,fL+V((0,0,.02)),.44,.43,(1,.15,.1)); kR=ik(lR,fR+V((0,0,.02)),.44,.43,(1,-.2,.1))
        C,T,B,G={'bloc':(m['coat'],m['trou'],m['lea'],m['lea']),'union':(m['ucoat'],m['utrou'],m['pearl'],m['pearl']),'guard':(m['gcoat'],m['gtrou'],m['lea'],m['cream'])}[f]
        blob([(lL,.105,kL,.078),(kL,.078,fL+V((0,0,.12)),.06),(lR,.105,kR,.078),(kR,.078,fR+V((0,0,.12)),.06),(hip+V((0,.06,0)),.13,hip-V((0,.06,0)),.13)],T)
        for F,K_ in((fL,kL),(fR,kR)):
            up=(K_-F).normalized(); toe=V((1,0,0)); 
            if pose in('kneel','shoulderkneel') and F is fR: toe=V((.35,0,-.6)).normalized()
            if pose=='run' and F is fR: toe=V((.5,0,-.75)).normalized()
            blob([(F+V((0,0,.0)),.066,F+toe*.13-V((0,0,.028 if toe.z==0 else 0)),.055),(F,.068,F+up*.26,.078),],B,.012,4)
        top=.0 if f=='union' else .0
        body=[(hip+V((0,.045,.06)),.118,c+V((0,.06,-.05)),.138),(hip+V((0,-.045,.06)),.118,c+V((0,-.06,-.05)),.138),(c+V((0,.12,.0)),.12,c+V((0,-.12,.0)),.12),(c,.1,neck,.06),(sL,.08,eL,.062),(eL,.062,hL+(eL-hL).normalized()*.09,.052),(sR,.08,eR,.062),(eR,.062,hR+(eR-hR).normalized()*.09,.052)]
        if f!='union':# greatcoat skirts follow the thighs
            q=.62 if f=='bloc' else .5
            for l,k_,s in((lL,kL,1),(lR,kR,-1)): body+= [(l+V((0,s*.0,.03)),.12,l.lerp(k_,q)+V((-.01,s*.03,0)),.135)]
            body+=[(hip+V((-.05,0,0)),.14,hip.lerp((kL+kR)/2,q)+V((-.09,0,.0)),.12)]
        blob(body,C)
        for h_ in(hL,hR): blob([(h_+V((0,.0,-.01)),.05*STY['hand'],h_+V((.02,0,.025)),.045*STY['hand'])],G,.011,3)
        # belt, webbing, faction kit
        d=(c-hip).normalized(); rot=math.atan2(d.x,d.z)
        with at(*hip,ry=rot):
            lathe([(.125,-.028),(.142,-.028),(.142,.028),(.125,.028)],0,0,.1,m['lea'] if f!='union' else m['chrome'],sy=1.28)
            if f=='bloc':
                for s in(-1,1): 
                    for i in range(2): box(.06,.08,.1,.165,s*(.07+.09*i),.1,m['lea'],.012,rz=s*(.15+.35*i))
                    tube([(.16,s*.08,.14),(.17,s*.1,.33),(.1,s*.12,.52),(-.08,s*.11,.5),(-.17,s*.07,.3),(-.16,s*.06,.12)],.017,m['lea'])
                box(.13,.3,.34,-.235,0,.36,m['canvas'],.04); cyl(.065,.36,-.235,0,.575,m['canvas'],'y',b=.03); box(.1,.13,.13,-.17,-.2,.05,m['canvas'],.03); cyl(.05,.16,-.16,.2,.04,m['old'],b=.02)
                prism([(-.09,0),(.09,0),(.06,.12),(-.06,.12)],.06,.02,.26,.42,m['yel'] if officer else m['helm'],b=.02,plane='xz')
            elif f=='union':
                lathe([(.0,.34),(.11,.3),(.125,.18),(.09,.0),(0,-.02)],.085,0,.28,m['pearl'],sy=1.5,seg=40)
                for i in range(3): box(.02,.14-.03*i,.014,.205-.006*i,0,.36+.045*i,m['glow'] if i==1 else m['chrome'],.004)
                lathe([(0,.0),(.09,.02),(.1,.1),(.1,.3),(.06,.4),(0,.42)],-.19,0,.2,m['chrome'],seg=32); 
                for i in range(3): ring(.103,.014,-.19,0,.27+i*.09,m['glow'] if i==1 else m['aub'],seg=32)
                for s in(-1,1): sph(.115,.0,s*.225,.47,m['pearl'],(1,.85,.8)); ring(.09,.01,0,s*.255,.43,m['chrome'],rx=s*.9,seg=28)
                for s in(-1,1): prism([(-.06,.12),(.1,.12),(.06,-.2),(-.05,-.2)],.025,.02,s*.19,-.02,m['pearl'],b=.01,rx=-s*.12)
            else:
                tube([(.14,-.13,.5),(.19,0,.34),(.17,.15,.16),(-.02,.24,.06),(-.17,.12,.18),(-.17,-.05,.42),(-.02,-.15,.57)],.024,m['cream'])
                for s in(-1,1):
                    for i in range(4): sph(.014,.17-.004*i,s*.055,.2+i*.085,m['brass'])
                    lathe([(0,.05),(.05,.045),(.09,.02),(.1,-.005),(.08,-.01)],0,s*.225,.52,m['brass'],rx=-s*.3,seg=28)
                    for i in range(7): a=i*pi/3.5; tube([(.09*math.cos(a),s*.235+.09*math.sin(a),.515),(.1*math.cos(a),s*.245+.1*math.sin(a),.46)],.009,m['brass'])
                cyl(.095,.34,-.24,0,.34,m['copper'],b=.04); [ring(.097,.012,-.24,0,.34+q,m['brass'],seg=32) for q in(-.1,.1)]; cyl(.02,.2,-.27,.06,.58,m['iron']); lathe([(.02,0),(.035,.03),(.03,.05)],-.27,.06,.67,m['brass'],seg=20); lathe([(0,0),(.045,0),(.045,.02),(0,.025)],-.335,0,.4,m['cream'],'x',ry=pi,seg=24)
                lathe([(.09,-.03),(.092,0),(.08,.03)],.0,0,.6,m['red'],sy=1.0)
        with at(*neck,ry=lean*.25,s=STY['head']): head(f,m,look,officer)
def ground(R,m,col='#5a4a35',seed=3,wood=True,dress=True,grass=True):
    """a miniature's display base: turned plinth, earth, stones, tufts"""
    if wood: lathe([(0,-.32),(R*1.1,-.32),(R*1.12,-.27),(R*1.08,-.2),(R*1.05,-.12),(R*1.07,-.07),(R*1.03,-.03),(R,-.03),(R*.985,-.3)],mt=m['plinth'],seg=128)
    n=90; noise.seed_set(seed)
    def f(bm):
        rings=[[bm.verts.new((0,0,0))]]
        for i in range(1,n+1):
            r=R*i/n; c=[]
            for j in range(180):
                a=2*pi*j/180; p=V((r*math.cos(a),r*math.sin(a),0)); h=noise.fractal(p*(1.6/R**.5)+V((seed,0,0)),1,2,5)*.035*R**.5; h*=min(1,(R-r)/(R*.06)); c.append(bm.verts.new((p.x,p.y,h-.0)))
            rings.append(c)
        for j in range(180): bm.faces.new((rings[0][0],rings[1][j],rings[1][(j+1)%180]))
        for a,b in zip(rings[1:],rings[2:]):
            for j in range(180): bm.faces.new((a[j],b[j],b[(j+1)%180],a[(j+1)%180]))
    mt=mat('earth'+col,col,0,.95,0,0,bump=.25,scale=.8); obj(bm2(f),mt)
    if not dress: return
    rr=random.Random(seed); k=R**.5
    for i in range(70):
        a=rr.random()*2*pi; r=R*(.35+.62*rr.random()**.6); q=.015+.06*rr.random()**3; sph(q*k,r*math.cos(a),r*math.sin(a),q*.2,m['stone'],(1,.8,.6),rz=rr.random()*6)
    if grass:
        gm=mat('grass','#8a8248',0,.9,0,0); 
        for i in range(16):
            a=rr.random()*2*pi; r=R*(.55+.4*rr.random())
            def g(bm):
                for _ in range(38):
                    t=rr.random()*6.28; u=rr.random()*.07; h=.08+rr.random()*.12; x,y=u*math.cos(t),u*math.sin(t); w=.006
                    bm.faces.new([bm.verts.new((x-w*math.sin(t),y+w*math.cos(t),0)),bm.verts.new((x+w*math.sin(t),y-w*math.cos(t),0)),bm.verts.new((x*1.9,y*1.9,h))])
            with at(r*math.cos(a),r*math.sin(a),0,s=k*.9): obj(bm2(g),gm,smooth=False)
