"""Render an original silent motion concept. Requires Pillow & ffmpeg, no OS integrations."""
import math,subprocess
from pathlib import Path
from PIL import Image,ImageDraw,ImageFont,ImageFilter
W,H,FPS=1280,720,30
O=Path(__file__).with_name("operating-layer-motion-study.mp4")
FONT="/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
BOLD="/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
MONO="/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
import functools
@functools.lru_cache(None)
def font(n=18,kind="r"):return ImageFont.truetype({"r":FONT,"b":BOLD,"m":MONO}[kind],n)
BG="#17191d"; WHITE="#f4f4ee"; MUTED="#b0b5bc"; LIME="#cfed86"; SKY="#a3cbed"; LILAC="#c8b4eb"; AMBER="#eab786"; LINE="#40454a"; INK="#24282b"
def lerp(a,b,u):return a+(b-a)*u
def clamp(x):return max(0,min(1,x))
def ease(x):x=clamp(x);return 1-(1-x)**3
def smooth(x):x=clamp(x);return x*x*(3-2*x)
def txt(d,x,y,s,n=17,c=WHITE,k="r",anchor=None):d.text((x,y),str(s),fill=c,font=font(n,k),anchor=anchor)
def rr(d,b,r=16,fill="#292d31",outline=None,w=1):d.rounded_rectangle(tuple(int(i) for i in b),radius=r,fill=fill,outline=outline,width=w)
def ln(d,pts,c=LINE,w=1):d.line(pts,fill=c,width=w)
def pill(d,x,y,s,color="#3b4147",fg=WHITE):
  ww=int(d.textlength(s,font=font(13)))+24;rr(d,(x,y,x+ww,y+26),13,color);txt(d,x+12,y+6,s,13,fg);return ww
def gradient(w,h,colors):
  im=Image.new("RGB",(w,h)); p=im.load()
  for y in range(h):
   for x in range(w):
    u=clamp((x/w)*.55+(y/h)*.65)
    i=min(len(colors)-2,int(u*(len(colors)-1)));f=u*(len(colors)-1)-i
    p[x,y]=tuple(int(lerp(colors[i][k],colors[i+1][k],f)) for k in range(3))
  return im
back=gradient(W,H,[(26,32,37),(31,38,43),(17,20,26)])
wall=gradient(1110,520,[(73,88,80),(56,69,76),(32,37,48)])
card_colors={"lime":"#d1eaa9","sky":"#a8c7ec","lilac":"#c4b2e9","amber":"#f0c4a0"}
def base(title,sub,idx):
 im=back.copy();d=ImageDraw.Draw(im)
 txt(d,40,25,"OPERATING LAYER",17,LIME,"b")
 txt(d,40,52,title,32,WHITE,"b")
 txt(d,1240,27,"MOTION STUDY  /  NOT A LIVE APP",13,MUTED,"m","ra")
 txt(d,1240,57,sub,14,MUTED,"r","ra")
 rr(d,(39,106,1241,647),20,"#121519",outline="#454a4d")
 for i in range(7):rr(d,(40+i*172,675,40+i*172+162,680),3,LIME if i==idx else "#40464a")
 txt(d,40,691,"macOS + Windows     •     UI behavior reference",12,MUTED)
 return im,d
def desktop(im,d,chrome=True):
 rr(d,(62,127,1218,626),12,"#242b31")
 im.paste(wall.resize((1156,499)),(62,127))
 if chrome:
  d.rectangle((62,127,1218,153),fill="#2c3439")
  txt(d,76,132,"Studio  /  Active workspace",12,WHITE,"b")
  txt(d,1201,132,"19:41    •    Connected",12,WHITE,"r","ra")
def window(d,b,title,rows=4,active=True):
 x,y,x2,y2=b;rr(d,b,12,"#e9eae5",outline="#5d6469",w=1)
 rr(d,(x,y,x2,y+34),10,"#d2d6d3")
 for a,c in enumerate(["#e59b97","#e7c282","#8bc29e"]):d.ellipse((x+14+a*15,y+11,x+23+a*15,y+20),fill=c)
 txt(d,x+65,y+9,title,13,INK,"b")
 for i in range(rows):
  if y+55+i*24<y2-14:
   rr(d,(x+18,y+50+i*24,x+29,y+61+i*24),3,"#9aa7a4")
   rr(d,(x+38,y+52+i*24,min(x2-15,x+160+(i%3)*42),y+57+i*24),2,"#b5bdba")
def card(d,x,y,w,h,label,value,color,small=""):
 rr(d,(x,y,x+w,y+h),16,color);txt(d,x+14,y+12,label,13,INK,"b")
 txt(d,x+14,y+35,value,30,INK,"m")
 if small:txt(d,x+14,y+h-23,small,12,INK)
def pointer(d,x,y):d.polygon([(x,y),(x,y+23),(x+6,y+16),(x+11,y+25),(x+15,y+22),(x+10,y+13),(x+19,y+13)],fill=WHITE,outline="#11171a")
def scene(t):
 if t<5:
  im,d=base("Slide Over","EDGE TO PANEL",0);desktop(im,d)
  window(d,(96,186,812,566),"Project documents",12)
  rr(d,(1197,331,1217,400),8,LIME);txt(d,1207,360,"‹",21,INK,"b","mm")
  u=ease((t-.5)/.8); px=int(1218-365*u)
  if u>0:
   rr(d,(px,171,px+345,610),20,"#25292e",outline="#596068")
   txt(d,px+18,190,"WORKSPACE",13,MUTED,"b");txt(d,px+18,213,"Studio",27,WHITE,"b")
   rr(d,(px+260,190,px+326,216),12,"#444c4b");txt(d,px+293,203,"PIN",12,LIME,"b","mm")
   card(d,px+18,257,150,104,"FOCUS",f"24:{max(0,59-int(t)):02}",card_colors["lime"],"Session running")
   card(d,px+176,257,150,104,"AGENT","Working",card_colors["lilac"],"Claude Code")
   rr(d,(px+18,375,px+326,438),14,"#374149")
   txt(d,px+31,388,"CURRENT PROJECT",12,SKY,"b");txt(d,px+31,410,"Photo archive   →",17,WHITE)
   rr(d,(px+18,452,px+326,516),14,"#343a3e");txt(d,px+31,464,"FILE ACTIONS",12,LIME,"b");txt(d,px+31,486,"Drop files here",17,WHITE)
   txt(d,px+18,575,"Esc to dismiss  •  Drag to detach",12,MUTED)
  pointer(d,int(lerp(1171,px+20,ease((t-.2)/1.0))),365)
 elif t<9:
  q=t-5;im,d=base("Arrange real windows","SNAP  /  RESTORE",1);desktop(im,d)
  rr(d,(79,166,638,600),14,None,outline=LIME,w=3);rr(d,(646,166,1201,600),14,None,outline=SKY,w=3)
  u=ease((q-.4)/.8)
  b=tuple(lerp(x,y,u) for x,y in zip((226,215,815,542),(82,168,635,598)))
  window(d,b,"Document review",14)
  v=ease((q-1.5)/.8);b=tuple(lerp(x,y,v) for x,y in zip((503,282,1117,577),(648,168,1198,598)))
  window(d,b,"Reference library",14)
  pill(d,84,605,"Layout saved" if q>2.5 else "Snap preview",LIME,INK)
 elif t<13:
  q=t-9;im,d=base("One keystroke, safely","BACKSPACE  /  TRASH ONLY",2);desktop(im,d)
  window(d,(204,186,1076,580),"File browser — test folder",0)
  for i,s in enumerate(["report-draft.pdf","photo-sample.png","notes.txt"]):
   if i==1 and q<2:rr(d,(228,276,1053,320),8,"#c1d4e8")
   if i==1 and q>=2:continue
   yy=241+i*52;rr(d,(239,yy+3,263,yy+30),4,"#8c9dac");txt(d,281,yy+7,s,17,INK)
  if q>=.6:rr(d,(540,420,747,483),13,"#25292d");txt(d,644,450,"Backspace",21,WHITE,"b","mm")
  if q>=2:
   rr(d,(400,491,876,544),14,"#2c3c35");txt(d,420,506,"Moved to Trash   ·   Undo",19,LIME,"b")
  txt(d,240,555,"Only when the file list has a verified selection.",13,INK)
 elif t<18:
  q=t-13;im,d=base("Drop Ring","FILE ACTIONS",3);desktop(im,d)
  x,y=640,363;u=ease((q-.5)/.6);r=35+130*u
  d.ellipse((x-r,y-r,x+r,y+r),fill="#202830",outline="#91a6b6",width=2)
  for i,s in enumerate(["Convert","Compress","Upscale","Transcribe","Edit","More"]):
   a=(-math.pi/2)+(2*math.pi*i/6);cx=x+math.cos(a)*110*u;cy=y+math.sin(a)*110*u
   if u>.1:
    rr(d,(cx-45,cy-17,cx+45,cy+17),9,LIME if i==0 else "#3d4a55")
    txt(d,cx,cy,s,13,INK if i==0 else WHITE,"b","mm")
  d.ellipse((x-45,y-45,x+45,y+45),fill="#b9d0e9");txt(d,x,y-7,"PNG",20,INK,"b","mm");txt(d,x,y+17,"DROP",11,INK,"m","mm")
  if q<.8:pointer(d,int(lerp(395,607,ease(q/.7))),int(lerp(223,335,ease(q/.7))))
  if q>2.4:
   rr(d,(870,231,1192,525),18,"#20272b",outline="#626c71")
   txt(d,892,252,"Convert to WebP",24,WHITE,"b")
   txt(d,892,292,"Input  •  photo-sample.png",14,MUTED)
   txt(d,892,320,"Output • photo-sample.webp",14,MUTED)
   rr(d,(892,352,1167,361),4,"#3d454b");rr(d,(892,352,892+275*ease((q-2.8)/1.2),361),4,LIME)
   txt(d,892,385,"Output verified" if q>=4.1 else "Processing…",18,LIME,"b")
   txt(d,892,419,"Original preserved",14,WHITE)
   txt(d,892,488,"Concept preview",12,MUTED)
 elif t<23:
  q=t-18;im,d=base("Ambient desktop","MEDIA  /  ORIGINAL SCENE",4);desktop(im,d,False)
  rr(d,(82,145,1198,606),13,"#4e6e68")
  d.rectangle((82,420,1198,606),fill="#b78d69");rr(d,(270,210,930,537),24,"#d1c9b8")
  cx,cy=513,373
  for r,col in [(151,"#25282c"),(140,"#35393c"),(132,"#25282c"),(115,"#383c3f"),(104,"#24282a"),(83,"#35393a"),(58,"#23292a")]:d.ellipse((cx-r,cy-r,cx+r,cy+r),fill=col)
  col="#b6d6a6" if q<2.5 else "#c9b2eb";d.ellipse((cx-45,cy-45,cx+45,cy+45),fill=col)
  angle=q*1.3;ln(d,[(cx,cy),(cx+32*math.cos(angle),cy+32*math.sin(angle))],INK,3)
  d.ellipse((cx-4,cy-4,cx+4,cy+4),fill="#eee9d8")
  ln(d,[(836,270),(818,408),(670,445)],"#62594d",8);d.ellipse((823,257,849,283),fill="#675748")
  rr(d,(957,214,1164,358),16,col);txt(d,975,230,"NOW PLAYING",12,INK,"b");txt(d,975,258,"Sample track",21,INK,"b");txt(d,975,293,"Metadata only",14,INK);txt(d,975,319,"▶   2:14",18,INK,"m")
  pill(d,957,383,"Playing scene",LIME,INK);pill(d,957,417,"Keep wallpaper","#344c46")
 elif t<28:
  q=t-23;im,d=base("A second control surface","REMOTE  /  ACKNOWLEDGED STATE",5);desktop(im,d)
  window(d,(91,182,825,565),"Host workspace",12)
  v=int(lerp(38,72,ease((q-1)/1.2)));rr(d,(105,492,431,545),11,"#28353b");txt(d,121,508,f"HOST BRIGHTNESS   {v}%",18,LIME,"b")
  rr(d,(744,271,1202,539),38,"#111418",outline="#767d83",w=2)
  rr(d,(755,282,1191,528),30,"#dfc6a6")
  txt(d,779,300,"●  Connected to Studio PC",16,INK,"b")
  rr(d,(780,335,983,493),16,"#a7cdeb");txt(d,797,349,"BRIGHTNESS",12,INK,"b");txt(d,797,373,f"{v}%",38,INK,"m")
  rr(d,(797,437,966,451),7,"#7894ac");rr(d,(797,437,797+169*v/100,451),7,INK)
  txt(d,797,464,"Host acknowledged",12,INK)
  rr(d,(997,335,1171,493),16,"#c6b2e7");txt(d,1011,349,"AGENT",12,INK,"b");txt(d,1011,377,"Working",25,INK,"b");txt(d,1011,416,"05:44",30,INK,"m");txt(d,1011,464,"Live widget",12,INK)
  pointer(d,797+169*v/100,439)
 else:
  q=t-28;im,d=base("One workspace, many tools","CONTEXT  /  FOCUS",6);desktop(im,d)
  rr(d,(184,185,1097,574),24,"#21262a",outline="#65717a")
  txt(d,210,204,"Today's workspace",28,WHITE,"b")
  txt(d,210,245,"Admin / Creative / Development",15,MUTED)
  colors=[card_colors["lime"],card_colors["sky"],card_colors["lilac"]]
  for i,(label,val,small) in enumerate([("PROJECT","Admin","Restore windows"),("FOCUS","23:58","Pause session"),("FILES","12","Ready to review")]):
   card(d,210+i*285,280,270,126,label,val,colors[i],small)
  for i,s in enumerate(["Recall","Atlas","Operator","Bureau"]):
   rr(d,(210+i*214,427,408+i*214,493),12,"#39434b");txt(d,224+i*214,447,s,19,WHITE,"b")
  txt(d,210,535,"Native actions  •  local-first  •  modules on demand",15,LIME,"b")
 return im
cmd=["ffmpeg","-y","-loglevel","error","-f","rawvideo","-pix_fmt","rgb24","-s",f"{W}x{H}","-r",str(FPS),"-i","-","-an","-c:v","libx264","-crf","20","-preset","fast","-threads","3","-pix_fmt","yuv420p","-movflags","+faststart",str(O)]
p=subprocess.Popen(cmd,stdin=subprocess.PIPE)
try:
 for f in range(32*FPS):p.stdin.write(scene(f/FPS).tobytes())
finally:p.stdin.close()
if p.wait():raise SystemExit("ffmpeg failed")
print(O,O.stat().st_size)
