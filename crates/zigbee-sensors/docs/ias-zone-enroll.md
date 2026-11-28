How the zone asks to be enrolled (ZCL8 8.2.2.1.3, which asks a server for
trip-to-pair with auto-enroll-response, or for auto-enroll-request):
`TripToPair` asks only when tripped and takes the CIE's unasked Zone Enroll
Response, so it covers auto-enroll-response too; `AutoRequest` asks as soon
as IAS_CIE_Address is written, and takes an unasked response as well.
