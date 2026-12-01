The status codes of ZCL8 Table 2-12, as octets. The deprecated codes
(0x82 to 0x84, 0x8A, 0x8F to 0x93, 0xC0 to 0xC2, 0xC4) are left out: the
table says which code replaces each. [`Status`](crate::stack::Status) has
the ones an [`Application`](crate::stack::Application) returns most as
constants of its own; `Status(status::NOT_AUTHORIZED)`, say, gives any other.
