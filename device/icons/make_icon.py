# Draws the Sontara icon: python3 make_icon.py device/icons (needs Pillow).
import sys
from PIL import Image, ImageDraw
out=sys.argv[1]
S=1024
img=Image.new("RGBA",(S,S),(0,0,0,0))
d=ImageDraw.Draw(img)
# Rounded charcoal tile with a faint warm rim.
d.rounded_rectangle((24,24,S-24,S-24),radius=200,fill=(22,22,22,255),outline=(70,52,16,255),width=14)
amber=(255,170,0,255); green=(38,208,124,255); red=(255,84,84,255)
# Faint grid
for y in (330,520,710):
    d.line((150,y,S-150,y),fill=(48,48,48,255),width=6)
# Four rising candles
cands=[(260,600,760,640,720,red),(420,470,690,500,620,green),(580,360,560,390,520,green),(740,220,440,250,380,amber)]
for x,wt,wb,bt,bb,col in cands:
    d.line((x,wt,x,wb),fill=col,width=16)
    d.rounded_rectangle((x-46,bt,x+46,bb),radius=14,fill=col)
# A rising trend line under them
pts=[(170,850),(340,800),(500,730),(660,620),(860,480)]
d.line(pts,fill=amber,width=26,joint="curve")
for p in pts[-1:]:
    d.ellipse((p[0]-30,p[1]-30,p[0]+30,p[1]+30),fill=amber)
big=img
big.resize((512,512),Image.LANCZOS).save(f"{out}/sontara.png")
big.resize((256,256),Image.LANCZOS).save(f"{out}/sontara.ico",sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
