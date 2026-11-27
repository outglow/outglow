Stores a record of the application, replacing the whole record (at most
160 octets).

`false` when the HAL refused the write: the supply is too low
([`Nv::nv_ready`](crate::hal::Nv::nv_ready)) or the storage has no room
until it has done its housekeeping ([`Nv::nv_fits`](crate::hal::Nv::nv_fits)).
Nothing is stored then, and the stack keeps no copy: an application that
must not lose the record keeps it and stores it again later (at its next
`tick` or wake). A device on mains never sees `false`.
