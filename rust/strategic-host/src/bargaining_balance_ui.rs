//! Native WWO HUD adapter for the reusable negotiation scale.
//! The bargaining owner supplies validated weights and owns the component lifecycle.
use crate::{formal_ui::Skin, overlay::Mesh};
use wwo_map_lab::negotiation_balance::{drawing::{self, Canvas, Color, Labels}, Balance};

struct HudCanvas<'a> { solid: &'a mut Mesh, text: &'a mut Mesh, skin: &'a Skin }
impl Canvas for HudCanvas<'_> {
    fn polygon(&mut self, points: &[[f32;2]], color: Color) { self.solid.shape(points,color); }
    fn line(&mut self, from:[f32;2], to:[f32;2], width:f32, color:Color) {
        self.solid.line(from,to,width,color);
    }
    fn text(&mut self, value:&str, origin:[f32;2], size:f32, width:f32, color:Color) {
        let start = self.text.vertices.len();
        let scale = size / 17.;
        self.skin.text(self.text,value,0,origin,width/scale,color);
        for vertex in &mut self.text.vertices[start..] {
            vertex.position[0] = origin[0]+(vertex.position[0]-origin[0])*scale;
            vertex.position[1] = origin[1]+(vertex.position[1]-origin[1])*scale;
        }
    }
}

pub fn draw(balance:&Balance, rect:[f32;4], skin:&Skin, solid:&mut Mesh, text:&mut Mesh) {
    drawing::draw(balance,&mut HudCanvas { solid,text,skin },rect,&Labels {
        title: skin.choose("交涉 · 筹码天平","Negotiation · Balance of offers"),
        left: skin.choose("我方筹码","Our offer"),
        right: skin.choose("对方筹码","Their offer"),
    });
}
