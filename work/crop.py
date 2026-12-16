import sys; sys.path.insert(0,"filmprof")
from reference import *
from PIL import Image, ImageDraw
P=load_photo("E:/photo/raw/롯데월드/DSC_0091.JPG",6000); P=P[1150:1650,2300:2900]; o=[]
for f,k in [("kodak_portra_400",None),("kodak_portra_800",None),("kodak_gold_200",None),("kodak_tri_x_400",None),("kodak_tmax_100",None),("ilford_delta_3200",None)]:
    # frame 36 mm over 6000 px = 6 um; crop keeps that pitch
    o.append(render(P,f,k,frame=36*600/6000))
im=np.concatenate([np.concatenate(o[:3],1),np.concatenate(o[3:],1)]); Image.fromarray(im).save("work/crop.png")
