# Certificate trust bundle

Mozilla CA certificates converted by curl, retrieved from https://curl.se/ca/cacert.pem.
The download was checked against the published SHA-256 digest. The PEM header
contains its generation date. Source and licensing information at
https://curl.se/docs/caextract.html. Licensed under MPL 2.0
https://www.mozilla.org/MPL/2.0/.

This bundle is used only by the explicit certificate diagnostic tool. It does
not alter the trust policy of other applications. To refresh, download both
cacert.pem and cacert.pem.sha256, verify the digest and replace this file.
