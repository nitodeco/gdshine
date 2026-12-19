shader_type   spatial ;
render_mode blend_mix,cull_back;
uniform vec4 tint:source_color=vec4( 1.0 ,0.5,0.25,1.);
uniform float strength:hint_range(0.,1.)=.5;
const float SCALE=2.;
float half_of(float value){return value*.5;}
void vertex()
{
VERTEX.y+=sin(TIME*SCALE)*strength;
}
void fragment(){
vec3 color=tint.rgb;
if(color.r>0.5){color*=2.0;}else if(color.g>0.5)
color*=0.5;
else{color=vec3(0.0);}



for(int index=0;index<4;index++){color+=vec3(float(index))*.1;}
ALBEDO=color;
}
