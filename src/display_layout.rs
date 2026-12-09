//! Pure, deterministic drag-and-snap geometry for the Ekranlar preview.
//! No Windows display APIs are called here. Applying a staged result is an
//! explicit action in settings_adwaita.rs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

fn overlap(a: (i32,i32), b: (i32,i32)) -> bool {
    (a.0 as i64) < b.1 as i64 && (b.0 as i64) < a.1 as i64
}

fn collides(rects: &[ScreenRect], index: usize, pos: Position) -> bool {
    let r=rects[index];
    rects.iter().enumerate().any(|(i,other)| i!=index
        && overlap((pos.x,pos.x.saturating_add(r.w)),(other.x,other.x.saturating_add(other.w)))
        && overlap((pos.y,pos.y.saturating_add(r.h)),(other.y,other.y.saturating_add(other.h))))
}

fn touches(a:ScreenRect,b:ScreenRect)->bool {
    ((a.x.saturating_add(a.w)==b.x || b.x.saturating_add(b.w)==a.x)
        && overlap((a.y,a.y.saturating_add(a.h)),(b.y,b.y.saturating_add(b.h))))
    || ((a.y.saturating_add(a.h)==b.y || b.y.saturating_add(b.h)==a.y)
        && overlap((a.x,a.x.saturating_add(a.w)),(b.x,b.x.saturating_add(b.w))))
}

fn connected(rects:&[ScreenRect])->bool {
    if rects.is_empty(){return true;}
    let mut seen=vec![false;rects.len()];
    let mut queue=vec![0usize];
    seen[0]=true;
    while let Some(i)=queue.pop() {
        for j in 0..rects.len() {
            if !seen[j] && touches(rects[i],rects[j]) {
                seen[j]=true;
                queue.push(j);
            }
        }
    }
    seen.iter().all(|&v|v)
}

fn clamp_i64(value: i64) -> i32 {
    value.clamp(-30000,30000) as i32
}

fn clamp_overlap(wanted:i32, other_start:i32, other_size:i32, dragged_size:i32)->i32 {
    let low=other_start.saturating_sub(dragged_size.saturating_sub(1));
    let high=other_start.saturating_add(other_size.saturating_sub(1));
    wanted.clamp(low, high)
}

/// Attach the dragged monitor to the closest valid side of another monitor.
/// A gap-free, non-overlapping connection is required for cursor traversal.
/// Near 25 physical pixels of an aligned top/bottom edge we snap the offset.
pub fn snap_position(rects:&[ScreenRect], index:usize, desired:Position)->Option<Position> {
    if rects.len()<2 || index>=rects.len(){return None;}
    let moving=rects[index];
    let mut best:Option<(i64,Position)>=None;
    for (i,other) in rects.iter().enumerate() {
        if i==index {continue;}
        let snap=|value:i32,edge:i32| if value.abs_diff(edge)<=25 {edge} else {value};
        let candidates=[
            Position{
                x:clamp_i64(other.x as i64+other.w as i64),
                y:clamp_overlap(snap(desired.y,other.y),other.y,other.h,moving.h)
            },
            Position{
                x:clamp_i64(other.x as i64-moving.w as i64),
                y:clamp_overlap(snap(desired.y,other.y),other.y,other.h,moving.h)
            },
            Position{
                x:clamp_overlap(snap(desired.x,other.x),other.x,other.w,moving.w),
                y:clamp_i64(other.y as i64+other.h as i64)
            },
            Position{
                x:clamp_overlap(snap(desired.x,other.x),other.x,other.w,moving.w),
                y:clamp_i64(other.y as i64-moving.h as i64)
            },
        ];
        for candidate in candidates {
            if collides(rects,index,candidate){continue;}
            let mut test=rects.to_vec();
            test[index].x=candidate.x;
            test[index].y=candidate.y;
            if !connected(&test){continue;}
            let dx=candidate.x as i64-desired.x as i64;
            let dy=candidate.y as i64-desired.y as i64;
            let distance=dx*dx+dy*dy;
            if best.is_none_or(|(score,_)|distance<score) {
                best=Some((distance,candidate));
            }
        }
    }
    best.map(|(_,position)|position)
}

/// Preview layout with the dragged monitor snapped next to a neighbor. When
/// dragging the primary monitor, translate the other screens instead: Windows'
/// primary display must remain at the virtual-desktop origin (0, 0).
pub fn arrange(rects:&[ScreenRect], index:usize, desired:Position)->Option<Vec<Position>> {
    let chosen=snap_position(rects,index,desired)?;
    let mut positions=rects.iter().map(|r|Position{x:r.x,y:r.y}).collect::<Vec<_>>();
    positions[index]=chosen;
    if rects[index].primary {
        for p in &mut positions {
            p.x=clamp_i64(p.x as i64-chosen.x as i64);
            p.y=clamp_i64(p.y as i64-chosen.y as i64);
        }
    }
    let mut projected=rects.to_vec();
    for (r,p) in projected.iter_mut().zip(&positions){r.x=p.x;r.y=p.y;}
    if projected.iter().enumerate().any(|(i,r)|collides(&projected,i,Position{x:r.x,y:r.y})){
        return None;
    }
    if !connected(&projected){return None;}
    Some(positions)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dual()->Vec<ScreenRect>{vec![
        ScreenRect{x:0,y:0,w:1920,h:1080,primary:true},
        ScreenRect{x:1920,y:0,w:1920,h:1080,primary:false},
    ]}
    #[test]
    fn drag_secondary_to_left_snaps_and_keeps_primary_at_origin() {
        let p=arrange(&dual(),1,Position{x:-1900,y:18}).unwrap();
        assert_eq!(p,[Position{x:0,y:0},Position{x:-1920,y:0}]);
    }
    #[test]
    fn drag_primary_to_right_translates_every_other_display(){
        let p=arrange(&dual(),0,Position{x:3800,y:0}).unwrap();
        assert_eq!(p,[Position{x:0,y:0},Position{x:-1920,y:0}]);
    }
    #[test]
    fn vertical_offset_can_be_adjusted_without_gap(){
        let p=arrange(&dual(),1,Position{x:1940,y:170}).unwrap();
        assert_eq!(p[1],Position{x:1920,y:170});
    }
    #[test]
    fn snapping_above_works(){
        let p=arrange(&dual(),1,Position{x:0,y:-1070}).unwrap();
        assert_eq!(p[1],Position{x:0,y:-1080});
    }
    #[test]
    fn never_overlaps_third_screen(){
        let screens=vec![
            ScreenRect{x:0,y:0,w:1920,h:1080,primary:true},
            ScreenRect{x:1920,y:0,w:1920,h:1080,primary:false},
            ScreenRect{x:3840,y:0,w:1920,h:1080,primary:false},
        ];
        let p=arrange(&screens,2,Position{x:1930,y:50}).unwrap();
        assert_ne!(p[2],Position{x:1920,y:50});
    }
    #[test]
    fn moving_bridge_keeps_all_screens_connected(){
        let screens=vec![
            ScreenRect{x:0,y:0,w:1920,h:1080,primary:true},
            ScreenRect{x:1920,y:0,w:1920,h:1080,primary:false},
            ScreenRect{x:3840,y:0,w:1920,h:1080,primary:false}
        ];
        let p=arrange(&screens,1,Position{x:0,y:-1080}).unwrap();
        let mut projected=screens.clone();
        for (r,pos) in projected.iter_mut().zip(&p){r.x=pos.x;r.y=pos.y;}
        assert!(connected(&projected));
    }
    #[test]
    fn eight_monitors_can_be_arranged_without_overlap_or_disconnection(){
        let screens=(0..8).map(|i|ScreenRect {
            x:i*1280,y:0,w:1280,h:720,primary:i==0,
        }).collect::<Vec<_>>();
        assert!(connected(&screens));
        let moved=arrange(&screens,7,Position{x:7680,y:-720}).unwrap();
        let mut projected=screens.clone();
        for (r,pos) in projected.iter_mut().zip(moved){r.x=pos.x;r.y=pos.y;}
        assert!(connected(&projected));
        for (i,r) in projected.iter().enumerate(){
            assert!(!collides(&projected,i,Position{x:r.x,y:r.y}));
        }
    }
}
