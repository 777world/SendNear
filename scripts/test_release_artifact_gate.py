"""Pure regression tests for release checks, no credentials or signed files."""
import unittest
from verify_release_artifacts import check_android,check_windows_status
class ReleaseGateTests(unittest.TestCase):
    hash="a"*64
    badging="package: name='com.example.product' versionCode='1' versionName='1.0'\ntargetSdkVersion:'36'\n"
    cert="Verified using v2 scheme (APK Signature Scheme v2): true\nVerified using v3 scheme (APK Signature Scheme v3): true\nSigner #1 certificate SHA-256 digest: "+"a"*64
    def test_valid_android(self):
        self.assertEqual(check_android(self.badging,self.cert,"com.example.product",self.hash,36)["version"],"1.0")
    def test_invalid_android(self):
        for badging,cert,package,signer in (
            (self.badging+"application-debuggable\n",self.cert,"com.example.product",self.hash),
            (self.badging,self.cert,"com.example.other",self.hash),
            (self.badging.replace("1.0","1.0-internal"),self.cert,"com.example.product",self.hash),
            (self.badging.replace("'36'","'33'"),self.cert,"com.example.product",self.hash),
            (self.badging,self.cert.replace("v3): true","v3): false"),"com.example.product",self.hash),
            (self.badging,self.cert,"com.example.product","b"*64),
            (self.badging,self.cert+"\nSigner #2 certificate SHA-256 digest: "+self.hash,"com.example.product",self.hash),
            (self.badging,self.cert+"\nSigner #1 certificate DN: CN=Android Debug","com.example.product",self.hash),
        ):
            with self.assertRaises(ValueError):check_android(badging,cert,package,signer,36)
    def test_windows(self):
        valid={"status":"Valid","timestamp":True,"signer_sha256":self.hash}
        check_windows_status(valid,self.hash)
        for change in ({"status":"NotSigned"},{"timestamp":False},{"signer_sha256":"b"*64}):
            with self.assertRaises(ValueError):check_windows_status(dict(valid,**change),self.hash)
if __name__=="__main__":unittest.main()
