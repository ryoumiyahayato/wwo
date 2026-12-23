/// Coordinates are in the same physical-window pixels as the overlay meshes and winit input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Drawer, Desk(crate::formal_ui::gameplay::Drawer), Event, Country, Selection, PlaceDetails,
    Transport, Dashboard, Page(crate::formal_ui::Page), International, Regional, MarketMap,
    Menu(crate::formal_ui::Menu), Messages, Search, Resources, Logistics, Staff,
    Legend(super::Mode), LogisticsLegend, BuildInfo, RendererInfo,
}

#[derive(Clone, Copy)]
struct Capture { kind: Kind, grab: [f32; 2], dimensions: [f32; 2] }

#[derive(Default)]
pub(crate) struct Layout {
    origins: Vec<(Kind, [f32; 2])>,
    capture: Option<Capture>,
}

fn clamp(size: [u32; 2], dimensions: [f32; 2], origin: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| origin[i].clamp(0., (size[i] as f32 - dimensions[i]).max(0.)))
}

impl Layout {
    pub fn bounds(&self, kind: Kind, size: [u32; 2], [x,y,w,h]: [f32; 4]) -> [f32; 4] {
        let origin=self.origins.iter().find(|row|row.0==kind).map_or([x,y],|row|row.1);
        let [l,t] = clamp(size, [w,h], origin);
        [l,t,w,h]
    }
    #[cfg(test)]
    pub fn begin(&mut self, kind: Kind, rect: [f32; 4], at: [f64; 2]) -> bool {
        self.begin_title(kind, rect, at, rect[2]-54., 34.)
    }
    pub fn begin_title(&mut self, kind: Kind, [x,y,w,h]: [f32; 4], at: [f64; 2],
        title_width: f32, title_height: f32) -> bool {
        let grab = [at[0] as f32 - x, at[1] as f32 - y];
        // Never steal clicks from the close button on the right, or from the rows below the title.
        if !(0. .. title_width.min(w)).contains(&grab[0]) || !(0. .. title_height.min(h)).contains(&grab[1]) { return false; }
        self.capture=Some(Capture { kind, grab, dimensions:[w,h] }); true
    }
    pub fn moving(&self) -> bool { self.capture.is_some() }
    pub fn captured(&self) -> Option<Kind> { self.capture.map(|capture|capture.kind) }
    pub fn motion(&mut self, size:[u32; 2], at:[f64; 2]) -> bool {
        let Some(c) = self.capture else { return false; };
        let origin=clamp(size, c.dimensions,[at[0] as f32 - c.grab[0], at[1] as f32 - c.grab[1]]);
        if let Some(row)=self.origins.iter_mut().find(|row|row.0==c.kind) { row.1=origin; }
        else { self.origins.push((c.kind,origin)); }
        true
    }
    pub fn release(&mut self) -> bool { self.capture.take().is_some() }
}

// Cached panels may outlive the world snapshot used to draw them.
pub(crate) fn shift(vertices: &mut [crate::compact::Vertex], [dx,dy]: [f32;2]) {
    if dx==0. && dy==0. {return;}
    for vertex in vertices {
        vertex.position[0]+=dx;
        vertex.position[1]+=dy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floating_title_capture_preserves_grab_clamps_resize_and_keeps_other_panels_still() {
        let mut layout=Layout::default();
        let size=[1000,700];
        let rect=[22.,84.,416.,436.];
        assert!(!layout.begin(Kind::Drawer,rect,[411.,97.]));
        assert!(!layout.begin(Kind::Drawer,rect,[37.,140.]));
        assert!(layout.begin(Kind::Drawer,rect,[37.,94.]));
        assert!(layout.motion(size,[70.,80.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[55.,70.,416.,436.]);
        assert!(layout.motion(size,[1200.,1100.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[584.,264.,416.,436.]);
        assert_eq!(layout.bounds(Kind::Drawer,[640,480],rect),[224.,44.,416.,436.]);
        assert_eq!(layout.bounds(Kind::Selection,size,rect),rect);
        assert_eq!(layout.bounds(Kind::Country,size,rect),rect);
        assert!(layout.motion(size,[-100.,-50.]));
        assert_eq!(layout.bounds(Kind::Drawer,size,rect),[0.,0.,416.,436.]);
        assert!(layout.release());
        assert!(!layout.motion(size,[150.,150.]));
        assert!(!layout.release());
    }
}
