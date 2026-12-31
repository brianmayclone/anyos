"""Synthetic F-Droid index-v2 rows for the App Store."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "apps/store"))
from details_android import rows


APP = "org.example.viewer"
SIGNER = "b" * 64


def version(code, name, abi="x86_64", signer=SIGNER, sdk=23):
    digest = f"{code:064x}"
    return digest, {
        "file": {"name": f"/{APP}_{code}.apk", "size": code * 100, "sha256": digest},
        "manifest": {
            "versionCode": code, "versionName": name, "nativecode": [abi],
            "usesSdk": {"minSdkVersion": sdk}, "signer": {"sha256": [signer]},
            "usesPermission": [{"name": "android.permission.INTERNET"}],
            "usesPermissionSdk23": [{"name": "android.permission.CAMERA"}],
        },
    }


def index(*versions, **metadata):
    return {"packages": {APP: {"metadata": {"preferredSigner": SIGNER, **metadata},
                                "versions": dict(versions)}}}


class AndroidDetails(unittest.TestCase):
    def test_only_requested_ids_and_english_images(self):
        image = {"name": f"/{APP}/en-US/phoneScreenshots/First page.png"}
        data = index(version(2, "1.1"), authorName="Example\nTeam", webSite="https://example.org",
                     license="MIT", description={"en-US": "Do not copy"},
                     screenshots={"phone": {"de": [{"name": f"/{APP}/de/other.png"}],
                                            "en-US": [image, image, {"name": "//outside.example/x.png"},
                                                      {"name": f"/{APP}/../other.png"}]}})
        self.assertEqual(list(rows(data, {"org.example.other"})), [])
        self.assertEqual(list(rows(data, {APP})), [(
            APP, "Example Team", "https://example.org", "1.1", "200", "", "MIT", "",
            f"https://f-droid.org/repo/{APP}/en-US/phoneScreenshots/First%20page.png",
            "android.permission.CAMERA, android.permission.INTERNET", "en", "",
        )])

    def test_version_matches_axe(self):
        data = index(version(5, "2", signer="c" * 64), version(4, "2", sdk=35),
                     version(3, "2", "armeabi-v7a"), version(2, "1", "arm64-v8a"), version(1, "1"))
        self.assertEqual(next(rows(data, {APP}))[3:5], ("1", "100"))
        data = index(version(1, "1"), version(2, "2", "arm64-v8a"))
        self.assertEqual(next(rows(data, {APP}))[3:5], ("2", "200"))

    def test_unknown_fields_stay_empty(self):
        data = index(version(1, "1", sdk=35), webSite="javascript:alert(1)")
        self.assertEqual(next(rows(data, {APP})), (APP, "", "", "", "", "", "", "", "", "", "en", ""))


if __name__ == "__main__":
    unittest.main()
