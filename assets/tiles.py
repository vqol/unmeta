#!/usr/bin/env python3
"""draws the moving tiles at the top of the readme: assets/tiles.svg. run it again after changing something in here.
github shows it as a picture, so no scripts in there and only fonts people already have"""
import html,os,random
R=os.path.dirname(os.path.abspath(__file__))+'/'
logo=open(R+'logo.svg').read(); inner=logo[logo.index('<defs>'):logo.index('</svg>')]
random.seed(9); hx=lambda n:''.join(random.choice('0123456789abcdef') for _ in range(n))
MONO='ui-monospace,SFMono-Regular,Menlo,Consolas,monospace'; SANS='-apple-system,BlinkMacSystemFont,Segoe UI,Helvetica,Arial,sans-serif'
COLORS=dict(word='#eaf4ff',card='#141a23',line='#263041',text='#e6edf3',dim='#8b98a9',blue='#5ab0ff',green='#5ee7c0',red='#ff7b86')
def save(name,w,h,body,css,label):
    s=f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img" aria-label="{html.escape(label)}"><style>.word{{fill:$word}}text{{white-space:pre}}.m{{font-family:{MONO}}}.s{{font-family:{SANS}}}{css}@media (prefers-reduced-motion:reduce){{*{{animation-duration:.01s!important;animation-iteration-count:1!important}}}}</style>{body}</svg>'
    for k,v in COLORS.items(): s=s.replace('$'+k,v)
    open(R+name+'.svg','w').write(s)
grid='<radialGradient id="g" cx=".5" cy="0" r="1"><stop offset="0" stop-color="#36a6ff" stop-opacity=".22"/><stop offset="1" stop-color="#4a55f2" stop-opacity="0"/></radialGradient>'

W=900; css='.f{animation:fl .4s steps(1) infinite}.f2{animation-delay:-.2s}@keyframes fl{0%{opacity:1}50%,100%{opacity:0}}'
card=lambda x,y,w,h,extra='':f'<rect x="{x+.5}" y="{y+.5}" width="{w-1}" height="{h-1}" rx="20" fill="$card" stroke="$line"/>'+extra
txt=lambda x,y,s,size,fill='$text',cls='s',more='':f'<text class="{cls}" x="{x}" y="{y}" font-size="{size}" fill="{fill}" {more}>{html.escape(s)}</text>'
o=[f'<defs>{grid}</defs>']
o.append(card(0,0,560,220)+f'<rect width="560" height="220" rx="20" fill="url(#g)"/><g transform="translate(82 28) scale(1.14)">{inner}</g>'+txt(280,190,'unlocks the encrypted files inside android apps and games',16,'$dim',more='text-anchor="middle"'))
o.append(card(576,0,324,220)); D=7
o.append(txt(600,36,'my-game.apk',15,'$text','s','font-weight="600"'))
for i,n in enumerate(['main.luac','player.luac','level.luac','01.json','02.json','03.json']):
    y=66+i*24; a=(1+i*.45)/D*100
    css+=f'.o{i}{{animation:o{i} {D}s linear infinite}}.x{i}{{animation:x{i} {D}s linear infinite}}@keyframes o{i}{{0%,{a:.1f}%{{opacity:0}}{a+3:.1f}%,95%{{opacity:1}}100%{{opacity:0}}}}@keyframes x{i}{{0%,{a:.1f}%{{opacity:1}}{a+3:.1f}%,95%{{opacity:0}}100%{{opacity:1}}}}'
    o.append(f'<g class="x{i}"><g class="f">{txt(600,y,hx(18),14,"$dim","m")}</g><g class="f f2">{txt(600,y,hx(18),14,"$dim","m")}</g>{txt(874,y,"locked",13,"$red","s","text-anchor=\'end\'")}</g><g class="o{i}">{txt(600,y,n,14,"$text","m")}{txt(874,y,"open",13,"$green","s","text-anchor=\'end\'")}</g>')
for i,(n,a,c) in enumerate([('unity','the metadata, whatever','the encryption'),('cocos','scripts and assets,','js and lua'),('godot','3 and 4, scripts','and packs'),('anything else','normal ciphers, when the','key is in the app')]):
    x=i*229; o.append(card(x,236,213,124)+txt(x+22,276,n,21,'$text','s','font-weight="700"')+txt(x+22,308,a,14,'$dim')+txt(x+22,328,c,14,'$dim'))
for i,(n,c) in enumerate([('18','unity ciphers, in tests'),('15','unity versions'),('0','files saved when unsure')]):
    x=i*305.3; o.append(card(x,376,289.4,92)+txt(x+22,436,n,40,'$blue','s','font-weight="800"')+txt(x+(82 if len(n)>1 else 58),429,c,15,'$dim'))
save('tiles',W,469,''.join(o),css,'unmeta: unlocks the encrypted files inside android apps and games')
