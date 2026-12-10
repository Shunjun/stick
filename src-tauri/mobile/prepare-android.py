"""Install Stick's share/lifecycle adapter after running tauri android init."""
from pathlib import Path
import shutil
import xml.etree.ElementTree as ET

here = Path(__file__).resolve().parent
main = here.parent / "gen/android/app/src/main"
manifest = main / "AndroidManifest.xml"
uri = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", uri)
name = f"{{{uri}}}name"
tree = ET.parse(manifest)
root = tree.getroot()
for permission in ("INTERNET", "ACCESS_NETWORK_STATE", "ACCESS_WIFI_STATE", "CHANGE_WIFI_MULTICAST_STATE"):
    full = f"android.permission.{permission}"
    if not any(p.get(name) == full for p in root.findall("uses-permission")):
        root.insert(0, ET.Element("uses-permission", {name: full}))
app = root.find("application")
app.set(f"{{{uri}}}allowBackup", "false")
activity = next(a for a in app.findall("activity") if a.get(name).endswith("MainActivity"))
if not any(action.get(name) == "android.intent.action.SEND" for action in activity.findall("intent-filter/action")):
    share = ET.SubElement(activity, "intent-filter")
    ET.SubElement(share, "action", {name: "android.intent.action.SEND"})
    ET.SubElement(share, "category", {name: "android.intent.category.DEFAULT"})
    ET.SubElement(share, "data", {f"{{{uri}}}mimeType": "text/plain"})
target, = main.rglob("MainActivity.kt")
if not target.read_text().startswith("package io.stickclip.app"):
    raise SystemExit("Unexpected Android package in generated MainActivity.kt")
shutil.copyfile(here / "android/MainActivity.kt", target)
shutil.copytree(here.parent / "icons/android", main / "res", dirs_exist_ok=True)
ET.indent(tree)
tree.write(manifest, encoding="utf-8", xml_declaration=True)
