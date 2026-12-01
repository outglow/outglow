The data type identifiers of ZCL8 Table 2-10 an attribute of the core or of
the applications in this repository has, plus the other plain numbers of
the same widths. The core encodes and checks a value by its type (the
length of a Write Attributes record, an analog or discrete type for
reporting), so the type in an
[`AttrInfo`](crate::stack::AttrInfo) has to be the one the cluster
specifies.
