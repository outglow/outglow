Serves a command of a client to the Groups server, for
[`Application::command`](crate::stack::Application::command); returns what
that returns, with the response, if any, in `rsp` (its header from
[`ZclCommand::respond`](crate::stack::ZclCommand::respond)). `None` for a
payload too short (MALFORMED_COMMAND); the core then drops what `rsp` holds.

| Command | Effect | Answer |
|---|---|---|
| Add Group (0x00) | [`Cx::group_add`](crate::stack::Cx::group_add); the name is ignored | Add Group Response with its status: SUCCESS (also when the group was there), INVALID_VALUE outside 0x0001–0xFFF7, INSUFFICIENT_SPACE for a full table |
| View Group (0x01) | none | View Group Response: SUCCESS or NOT_FOUND ([`Cx::group_status`](crate::stack::Cx::group_status)), an empty name |
| Get Group Membership (0x02) | none | the free capacity, then every group of the table for a count of 0, else each group of the request's list that is in the table, in the request's order |
| Remove Group (0x03) | when the group is in the table, [`Cx::group_remove`](crate::stack::Cx::group_remove) and the hook with [`Removed::Group`] | Remove Group Response: SUCCESS, NOT_FOUND, or INVALID_VALUE outside 0x0001–0xFFF7 |
| Remove All Groups (0x04) | [`Cx::groups_clear`](crate::stack::Cx::groups_clear), the hook with [`Removed::All`] | the Default Response, SUCCESS |
| Add Group If Identifying (0x05) | while the endpoint identifies ([`Cx::identifying`](crate::stack::Cx::identifying)), Add Group | the Default Response with the status of the add, SUCCESS when not identifying |

Any other command is UNSUP_COMMAND. A Default Response goes out by the
core's rules (unicast only, and for SUCCESS only when asked for).

The responses of Add, View and Remove Group are given only to a unicast
(3.6.2.3.1); a groupcast or a broadcast is carried out and not answered.
Get Group Membership answers every way it comes, except a broadcast or a
groupcast whose list has none of the node's groups (3.6.2.3.4.2: only to a
unicast, with a count of 0).
The hook runs after the table changed.
