Takes a write of IAS_CIE_Address: the CIE is the IEEE address written and
the endpoint it wrote from (`Cx::sender`, `CIE_EP` when unknown), stored at
once; with `Enroll::AutoRequest` the Zone Enroll Request goes out now
(ZCL8 8.2.2.1.3). Only the CIE (or its agent) writes this address; the zone
never looks for one itself.
