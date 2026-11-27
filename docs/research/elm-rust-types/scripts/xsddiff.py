import sys,os,glob,xml.etree.ElementTree as ET
XS='{http://www.w3.org/2001/XMLSchema}'
def load(d):
    T={}
    anon=0
    for f in sorted(glob.glob(os.path.join(d,'*.xsd'))):
        b=os.path.basename(f)
        if b in('modelinfo.xsd','types.xsd'): continue
        r=ET.parse(f).getroot()
        for ct in r.findall(XS+'complexType'):
            base=None
            for e in ct.iter():
                if e.tag in (XS+'extension',XS+'restriction') and e.get('base'): base=e.get('base'); break
            own_attrs={}; own_elems={}
            for a in ct.iter(XS+'attribute'): own_attrs[a.get('name') or a.get('ref')]=(a.get('type'),a.get('use'),a.get('default'))
            # direct elements (not nested anon)
            for e in ct.iter(XS+'element'): own_elems[e.get('name') or e.get('ref')]=(e.get('type'),e.get('minOccurs'),e.get('maxOccurs'))
            anon+=sum(1 for e in ct.iter(XS+'element') if e.find(XS+'complexType') is not None)
            T[ct.get('name')]=dict(base=base,abstract=ct.get('abstract')=='true',attrs=own_attrs,elems=own_elems,file=b)
    return T,anon
A,aa=load(sys.argv[1]); B,ab=load(sys.argv[2])
print('A types',len(A),'abstract',sum(t['abstract'] for t in A.values()),'anon',aa)
print('B types',len(B),'abstract',sum(t['abstract'] for t in B.values()),'anon',ab)
print('only in A:',sorted(set(A)-set(B)))
print('only in B:',sorted(set(B)-set(A)))
for n in sorted(set(A)&set(B)):
    a,b=A[n],B[n]
    diffs=[]
    if a['base']!=b['base']: diffs.append(f"base {a['base']}->{b['base']}")
    if a['abstract']!=b['abstract']: diffs.append(f"abstract {a['abstract']}->{b['abstract']}")
    for k in ('attrs','elems'):
        for x in sorted(set(a[k])|set(b[k])):
            if a[k].get(x)!=b[k].get(x): diffs.append(f"{k[:-1]} {x}: {a[k].get(x)} -> {b[k].get(x)}")
    if diffs: print(n,'|','; '.join(diffs))
