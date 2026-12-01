A record being written for the store: the bytes of an application's item
([`AppItem`](crate::hal::AppItem)) put one field after another, at most
[`NV_ITEM_MAX`](crate::stack::NV_ITEM_MAX) of them (what does not fit is
dropped, as the store would not keep a longer record).
