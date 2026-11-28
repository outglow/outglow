Writes the ZCL header of a cluster-specific response to this command into
`rsp`: the frame control, the manufacturer code when the command had one,
the command's transaction sequence number and the response's command
identifier `id` (ZCL8 2.4.1). The payload follows with `rsp`'s own writers.

The frame control is cluster specific with the Default Response disabled
(a response is not answered, 2.5.12.2), the direction the opposite of the
command's ([`to_client`](ZclCommand::to_client)): 0x19
([`FC_CLUSTER_RSP`](crate::stack::zcl_codes::FC_CLUSTER_RSP)) for the
answer of a server to a client, 0x11 for the answer of the application's
client side to a server, and with 0x04 and the code for a
manufacturer-specific command (2.4.1.1.2: a response to such a command
carries the same code).

```text
fn command(&mut self, cx, c, rsp) -> Option<Status> {
    let group = Reader::new(c.payload).u16()?;
    c.respond(rsp, VIEW_GROUP_RESPONSE);
    rsp.u8(cx.group_status(group).0);
    rsp.u16(group);
    Some(Status::SUCCESS)
}
```
