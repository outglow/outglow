The identifier a record is stored under: a record of the core
([`NvItem`]) or of the application ([`AppItem`]), both through `From`.

The HAL's [`Nv`] methods take it; [`get`](NvId::get) is the number to store
the record under, 1 to 254. Nothing else makes one, so a HAL never sees 0 or
255 and an application never reaches a record of the core.
