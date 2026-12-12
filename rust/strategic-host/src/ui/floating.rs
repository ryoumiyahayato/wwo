/// Coordinates are in the same physical-window pixels as the overlay meshes and winit input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Drawer, Country, Selection, PlaceDetails, Transport }

#[derive(Clone, Copy)]
struct Capture { kind: Kind, grab: [f32; 2], dimensions: [f32; 2] }

#[derive(Default)]
pub(crate) struct Layout {
    origins: [Option<[f32; 2]>; 5],
    capture: Option<Capture>,
}

fn clamp(size: [u32; 2], dimensions: [f32; 2], origin: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| origin[i].clamp(0., (size[i] as f32 - dimensions[i]).max(0.)))
}

impl Layout {
    pub fn bounds(&self, kind: Kind, size: [u32; 2], [x,y,w,h]: [f32; 4]) -> [f32; 4] {
        let [l,t] = clamp(size, [w,h], self.origins[kind as usize].unwrap_or([x,y]));
        [l,t,w,h]
    }
    pub fn begin(&mut self, kind: Kind, [x,y,w,h]: [f32; 4], at: [f64; 2]) -> bool {
        let grab = [at[0] as f32 - x, at[1] as f32 - y];
        // Never steal clicks from the close button on the right, or from the rows below the title.
        if !(0. .. (w-54.).max(0.)).contains(&grab[0]) || !(0. .. 34.).contains(&grab[1]) { return false; }
        self.capture=Some(Capture { kind, grab, dimensions:[w,h] }); true
    }
    pub fn moving(&self) -> bool { self.capture.is_some() }
    pub fn motion(&mut self, size:[u32; 2], at:[f64; 2]) -> bool {
        let Some(c) = self.capture else { return false; };
        self.origins[c.kind as usize]=Some(clamp(size, c.dimensions,
            [at[0] as f32 - c.grab[0], at[1] as f32 - c.grab[1]])); true
    }
    pub fn release(&mut self) -> bool { self.capture.take().is_some() }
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
