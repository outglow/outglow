The keep-alives an end device sends in each end-device timeout its parent
agreed to, 3: one every third of the timeout, so that two may be lost before
the parent forgets the child (R22 3.4.11.3.2 leaves the rate to the end
device; it must be faster than the timeout). The keep-alive is a poll
(`PARENT_INFO_KEEPALIVE_POLL` in `nwkParentInformation`) or an End Device
Timeout Request (`PARENT_INFO_KEEPALIVE_TIMEOUT_REQUEST`), whichever the
parent said it supports.
