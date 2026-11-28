use super::zcl_codes::{ty, CLUSTER_REVISION};
use super::{AttrInfo, Cx, Status, ZclCommand};
use crate::hal::Hal;
use crate::util::{Long, Reader};

pub const CLUSTER: u16 = 0x0004;
pub const REVISION: u16 = 3;
pub const NAME_SUPPORT: u16 = 0x0000;

pub const ADD_GROUP: u8 = 0x00;
pub const VIEW_GROUP: u8 = 0x01;
pub const GET_GROUP_MEMBERSHIP: u8 = 0x02;
pub const REMOVE_GROUP: u8 = 0x03;
pub const REMOVE_ALL_GROUPS: u8 = 0x04;
pub const ADD_GROUP_IF_IDENTIFYING: u8 = 0x05;

pub const RECEIVED: [u8; 6] = [ADD_GROUP, VIEW_GROUP, GET_GROUP_MEMBERSHIP, REMOVE_GROUP, REMOVE_ALL_GROUPS, ADD_GROUP_IF_IDENTIFYING];
pub const GENERATED: [u8; 4] = [ADD_GROUP, VIEW_GROUP, GET_GROUP_MEMBERSHIP, REMOVE_GROUP];

pub const ATTRIBUTES: [(u16, AttrInfo); 2] = [
    (NAME_SUPPORT, AttrInfo { ty: ty::MAP8, writable: false, reportable: false }),
    (CLUSTER_REVISION, AttrInfo { ty: ty::UINT16, writable: false, reportable: false }),
];
#[doc = include_str!("../../docs/groups-removed.md")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    Group(u16),
    All,
}
#[doc = include_str!("../../docs/groups-attributes.md")]
#[inline]
pub fn attributes(each: &mut dyn FnMut(u16, AttrInfo)) {
    for (id, info) in ATTRIBUTES {
        each(id, info);
    }
}
#[doc = include_str!("../../docs/groups-read.md")]
#[inline]
pub fn read(id: u16, out: &mut Long) -> Status {
    match id {
        NAME_SUPPORT => out.u8(0),
        CLUSTER_REVISION => out.u16(REVISION),
        _ => return Status::UNSUPPORTED_ATTRIBUTE,
    }
    Status::SUCCESS
}
#[doc = include_str!("../../docs/groups-commands.md")]
pub const fn commands(generated: bool) -> &'static [u8] {
    if generated {
        &GENERATED
    } else {
        &RECEIVED
    }
}
#[doc = include_str!("../../docs/groups-command.md")]
pub fn command<H: Hal>(cx: &mut Cx<'_, H>, c: &ZclCommand<'_>, rsp: &mut Long, mut removed: impl FnMut(Removed)) -> Option<Status> {
    let mut r = Reader::new(c.payload);
    let answered = match c.id {
        ADD_GROUP => {
            let group = r.u16()?;
            let status = cx.group_add(group);
            c.respond(rsp, ADD_GROUP);
            rsp.u8(status.0);
            rsp.u16(group);
            c.unicast
        }
        VIEW_GROUP => {
            let group = r.u16()?;
            c.respond(rsp, VIEW_GROUP);
            rsp.u8(cx.group_status(group).0);
            rsp.u16(group);
            rsp.u8(0);
            c.unicast
        }
        GET_GROUP_MEMBERSHIP => {
            let asked = r.u8()?;
            c.respond(rsp, GET_GROUP_MEMBERSHIP);
            rsp.u8(cx.groups_free() as u8);
            let count_at = rsp.len();
            rsp.u8(0);
            let mut count = 0;
            if asked == 0 {
                for g in cx.groups() {
                    rsp.u16(g);
                    count += 1;
                }
            } else {
                for _ in 0..asked {
                    let g = r.u16()?;
                    if cx.in_group(g) {
                        rsp.u16(g);
                        count += 1;
                    }
                }
            }
            rsp.set(count_at, count);
            c.unicast || asked == 0 || count != 0
        }
        REMOVE_GROUP => {
            let group = r.u16()?;
            c.respond(rsp, REMOVE_GROUP);
            let status = cx.group_status(group);
            if status == Status::SUCCESS {
                cx.group_remove(group);
                removed(Removed::Group(group));
            }
            rsp.u8(status.0);
            rsp.u16(group);
            c.unicast
        }
        REMOVE_ALL_GROUPS => {
            cx.groups_clear();
            removed(Removed::All);
            false
        }
        ADD_GROUP_IF_IDENTIFYING => {
            let group = r.u16()?;
            return Some(match cx.identifying(c.ep) {
                true => cx.group_add(group),
                false => Status::SUCCESS,
            });
        }
        _ => return Some(Status::UNSUP_COMMAND),
    };
    if !answered {
        rsp.clear();
    }
    Some(Status::SUCCESS)
}
