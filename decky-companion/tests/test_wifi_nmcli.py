"""Unit tests for py_modules/wifi_nmcli.py."""

from __future__ import annotations

import asyncio
from pathlib import Path
import sys
import unittest

PLUGIN_ROOT = Path(__file__).resolve().parents[1]
if str(PLUGIN_ROOT) not in sys.path:
    sys.path.insert(0, str(PLUGIN_ROOT))

from py_modules.wifi_nmcli import (  # noqa: E402
    NmcliResult,
    WifiNmcliClient,
    build_clean_nmcli_env,
    classify_security,
    parse_device_details,
    parse_frequency_band,
    parse_wifi_interface,
    parse_wifi_scan_list,
    redact_nmcli_args,
    split_nmcli_terse_fields,
)


class TestNmcliParsers(unittest.TestCase):
    def test_split_nmcli_terse_fields_handles_colons_backslashes_and_utf8(self) -> None:
        line = r"*:AA\:BB\:CC\:DD\:EE\:FF:我的\:家里\\5G:36:5180 MHz:866 Mbit/s:88:▂▄▆█:WPA2 WPA3"
        fields = split_nmcli_terse_fields(line)
        self.assertEqual(len(fields), 9)
        self.assertEqual(fields[0], "*")
        self.assertEqual(fields[1], "AA:BB:CC:DD:EE:FF")
        self.assertEqual(fields[2], r"我的:家里\5G")
        self.assertEqual(fields[3], "36")
        self.assertEqual(fields[4], "5180 MHz")
        self.assertEqual(fields[8], "WPA2 WPA3")

        # Trailing dangling backslash preserved safely
        self.assertEqual(split_nmcli_terse_fields("abc\\"), ["abc\\"])

    def test_build_clean_nmcli_env_strips_pyinstaller_mei(self) -> None:
        env = build_clean_nmcli_env(
            {
                "LD_LIBRARY_PATH": "/tmp/_MEI98765",
                "LD_LIBRARY_PATH_ORIG": "/usr/local/lib",
                "LANG": "zh_CN.UTF-8",
                "LC_ALL": "C",
            }
        )
        self.assertEqual(env["LD_LIBRARY_PATH"], "/usr/local/lib")
        self.assertEqual(env["LC_ALL"], "C.UTF-8")
        self.assertEqual(env["LANG"], "C.UTF-8")
        self.assertIn("/usr/bin", env["PATH"])

        env_no_orig = build_clean_nmcli_env({"LD_LIBRARY_PATH": "/tmp/_MEI111"})
        self.assertNotIn("LD_LIBRARY_PATH", env_no_orig)

    def test_redact_nmcli_args_masks_secrets(self) -> None:
        args = [
            "device",
            "wifi",
            "connect",
            "HomeNet",
            "password",
            "SuperSecret123!",
            "ifname",
            "wlan0",
        ]
        redacted = redact_nmcli_args(args)
        self.assertNotIn("SuperSecret123!", redacted)
        self.assertEqual(redacted[5], "<REDACTED>")

        mod_args = [
            "connection",
            "modify",
            "uuid",
            "11111111-1111-1111-1111-111111111111",
            "802-11-wireless-security.psk",
            "AnotherSecret!",
        ]
        redacted_mod = redact_nmcli_args(mod_args)
        self.assertNotIn("AnotherSecret!", redacted_mod)
        self.assertEqual(redacted_mod[-1], "<REDACTED>")

    def test_parse_frequency_band_and_security(self) -> None:
        self.assertEqual(parse_frequency_band("2437 MHz"), "2.4G")
        self.assertEqual(parse_frequency_band("5745 MHz"), "5G")
        self.assertEqual(parse_frequency_band("6115 MHz"), "6G")
        self.assertEqual(parse_frequency_band(""), "")

        self.assertTrue(classify_security("--")["is_open"])
        self.assertTrue(classify_security("WPA2 802.1X")["is_enterprise"])
        self.assertEqual(classify_security("WPA3 SAE")["type"], "wpa3")

    def test_parse_wifi_interface_prefers_managed_wifi(self) -> None:
        out = (
            "lo:loopback:unmanaged\n"
            "enp1s0:ethernet:unavailable\n"
            "wlan9:wifi:unmanaged\n"
            "wlan0:wifi:connected\n"
        )
        iface, state = parse_wifi_interface(out)
        self.assertEqual(iface, "wlan0")
        self.assertEqual(state, "connected")

    def test_parse_wifi_scan_list_deduplicates_and_merges_bands(self) -> None:
        out = "\n".join(
            [
                r" :11\:22\:33\:44\:55\:66:Office\:WiFi:6:2437 MHz:144 Mbit/s:65:▂▄▆_:WPA2",
                r"*:AA\:BB\:CC\:DD\:EE\:FF:Office\:WiFi:36:5180 MHz:866 Mbit/s:82:▂▄▆█:WPA2 WPA3",
                r" :22\:33\:44\:55\:66\:77::11:2462 MHz:130 Mbit/s:90:▂▄▆█:WPA2",  # hidden empty SSID skipped
                r" :33\:44\:55\:66\:77\:88:CorpNet:44:5220 MHz:540 Mbit/s:75:▂▄▆_:WPA2 802.1X",
            ]
        )
        nets = parse_wifi_scan_list(out)
        self.assertEqual(len(nets), 2)
        by_ssid = {n["ssid"]: n for n in nets}
        office = by_ssid["Office:WiFi"]
        self.assertTrue(office["in_use"])
        self.assertEqual(office["signal"], 82)
        self.assertEqual(office["bands"], ["2.4G", "5G"])
        self.assertTrue(by_ssid["CorpNet"]["is_enterprise"])

    def test_parse_device_details(self) -> None:
        out = "\n".join(
            [
                "GENERAL.STATE:100 (connected)",
                r"GENERAL.CONNECTION:Home\:5G",
                "GENERAL.CON-UUID:11111111-2222-3333-4444-555555555555",
                "IP4.ADDRESS[1]:192.0.2.42/24",
                "IP4.GATEWAY:192.0.2.1",
                "IP4.DNS[1]:223.5.5.5",
            ]
        )
        details = parse_device_details(out)
        self.assertEqual(details["connection_name"], "Home:5G")
        self.assertEqual(details["ipv4"], "192.0.2.42")
        self.assertEqual(details["gateway"], "192.0.2.1")
        self.assertEqual(details["dns"], ["223.5.5.5"])


class TestWifiNmcliClient(unittest.TestCase):
    def _run(self, coro):
        return asyncio.run(coro)

    def test_get_wifi_state_cached_default_and_uuid_mapping(self) -> None:
        calls: list[list[str]] = []
        home_uuid = "11111111-1111-1111-1111-111111111111"

        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls.append(args)
            if args == ["radio", "wifi"]:
                return NmcliResult(0, "enabled\n", "")
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:connected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                # Notice profile NAME ("Custom Profile") != actual SSID ("Home:5G")!
                return NmcliResult(
                    0,
                    f"Custom Profile:{home_uuid}:802-11-wireless:1730000000\n"
                    "eth0:22222222-2222-2222-2222-222222222222:802-3-ethernet:1730000001\n",
                    "",
                )
            if args[-1] == home_uuid and "802-11-wireless.ssid" in args[2]:
                return NmcliResult(
                    0,
                    r"802-11-wireless.ssid:Home\:5G" + "\n"
                    "802-11-wireless.hidden:no\n"
                    "802-11-wireless-security.key-mgmt:wpa-psk\n",
                    "",
                )
            if args == ["-t", "-f", "NAME,UUID,TYPE,DEVICE", "connection", "show", "--active"]:
                return NmcliResult(0, f"Custom Profile:{home_uuid}:802-11-wireless:wlan0\n", "")
            if "device" in args and "show" in args:
                return NmcliResult(
                    0,
                    "GENERAL.STATE:100 (connected)\n"
                    "GENERAL.CONNECTION:Custom Profile\n"
                    f"GENERAL.CON-UUID:{home_uuid}\n"
                    "IP4.ADDRESS[1]:192.0.2.15/24\n"
                    "IP4.GATEWAY:192.0.2.1\n",
                    "",
                )
            if args == ["networking", "connectivity"]:
                return NmcliResult(0, "portal\n", "")
            if "wifi" in args and "list" in args:
                self.assertIn("--rescan", args)
                self.assertEqual(args[args.index("--rescan") + 1], "no")
                return NmcliResult(
                    0,
                    r"*:AA\:BB\:CC\:DD\:EE\:FF:Home\:5G:36:5180 MHz:866 Mbit/s:91:▂▄▆█:WPA2"
                    + "\n",
                    "",
                )
            raise AssertionError(f"Unexpected nmcli call: {args}")

        client = WifiNmcliClient(runner=fake_runner)
        state = self._run(client.get_wifi_state(rescan=False))
        self.assertTrue(state["ok"])
        self.assertTrue(state["radio_enabled"])
        self.assertEqual(state["active"]["ssid"], "Home:5G")
        self.assertTrue(state["active"]["is_portal"])
        self.assertEqual(state["networks"][0]["saved_uuid"], home_uuid)
        self.assertTrue(state["saved_networks"][0]["is_active"])
        # Default cached open must NOT invoke `connectivity check`
        self.assertNotIn(["networking", "connectivity", "check"], calls)

    def test_iwd_already_scanning_treated_as_non_fatal(self) -> None:
        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            if args == ["radio", "wifi"]:
                return NmcliResult(0, "enabled\n", "")
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if "connection" in args:
                return NmcliResult(0, "", "")
            if "device" in args and "show" in args:
                return NmcliResult(0, "GENERAL.STATE:30 (disconnected)\n", "")
            if args[:2] == ["networking", "connectivity"]:
                return NmcliResult(0, "none\n", "")
            if "wifi" in args and "list" in args:
                if args[args.index("--rescan") + 1] == "yes":
                    return NmcliResult(
                        1,
                        "",
                        "Error: Scanning not allowed while already scanning.",
                    )
                return NmcliResult(
                    0,
                    r" :AA\:BB\:CC\:DD\:EE\:FF:CafeWiFi:6:2437 MHz:130 Mbit/s:77:▂▄▆_:WPA2\n",
                    "",
                )
            return NmcliResult(0, "", "")

        client = WifiNmcliClient(runner=fake_runner)
        state = self._run(client.get_wifi_state(rescan=True))
        self.assertTrue(state["ok"])
        self.assertIn("缓存", state["message"])
        self.assertEqual(len(state["networks"]), 1)
        self.assertEqual(state["networks"][0]["ssid"], "CafeWiFi")

    def test_connect_existing_saved_uses_uuid_and_updates_psk_on_retry(self) -> None:
        saved_uuid = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
        calls: list[list[str]] = []
        up_attempts = {"count": 0}

        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                return NmcliResult(0, f"OldName:{saved_uuid}:802-11-wireless:1700000000\n", "")
            if args[-1] == saved_uuid and "802-11-wireless.ssid" in args[2]:
                return NmcliResult(
                    0,
                    "802-11-wireless.ssid:TargetSSID\n"
                    "802-11-wireless.hidden:no\n"
                    "802-11-wireless-security.key-mgmt:wpa-psk\n",
                    "",
                )
            if args == ["--wait", "20", "connection", "up", "uuid", saved_uuid]:
                up_attempts["count"] += 1
                if up_attempts["count"] == 1:
                    return NmcliResult(
                        4,
                        "",
                        "Error: Connection activation failed: Secrets were required, but not provided.",
                    )
                return NmcliResult(0, "Connection successfully activated\n", "")
            if args[:4] == ["connection", "modify", "uuid", saved_uuid]:
                return NmcliResult(0, "", "")
            raise AssertionError(f"Unexpected call: {args}")

        client = WifiNmcliClient(runner=fake_runner)

        # First connect without password -> detects existing UUID, fails auth -> prompts for password
        res1 = self._run(client.connect_wifi("TargetSSID", password=None))
        self.assertFalse(res1["ok"])
        self.assertTrue(res1["needs_password"])
        self.assertEqual(res1["uuid"], saved_uuid)
        # Must NOT have called `device wifi connect` (would create duplicate profile)
        self.assertFalse(any("connect" in c and "device" in c for c in calls))

        # Second connect with new password -> modifies PSK in place on existing UUID
        res2 = self._run(client.connect_wifi("TargetSSID", password="NewPassword2026"))
        self.assertTrue(res2["ok"])
        self.assertEqual(res2["uuid"], saved_uuid)
        self.assertTrue(
            any(
                c[:4] == ["connection", "modify", "uuid", saved_uuid]
                and "802-11-wireless-security.psk" in c
                for c in calls
            )
        )

    def test_new_profile_failure_deletes_half_baked_profile(self) -> None:
        orphan_uuid = "99999999-8888-7777-6666-555555555555"
        state = {"created_orphan": False}
        deleted: list[str] = []

        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                if state["created_orphan"]:
                    return NmcliResult(
                        0, f"BadNet:{orphan_uuid}:802-11-wireless:1700000100\n", ""
                    )
                return NmcliResult(0, "", "")
            if args[-1] == orphan_uuid and "802-11-wireless.ssid" in args[2]:
                return NmcliResult(0, "802-11-wireless.ssid:BadNet\n", "")
            if "wifi" in args and "list" in args:
                return NmcliResult(0, "", "")
            if args[:5] == ["--wait", "20", "device", "wifi", "connect"]:
                state["created_orphan"] = True
                return NmcliResult(4, "", "Error: Secrets were required, bad password.")
            if args[:3] == ["connection", "delete", "uuid"]:
                deleted.append(args[3])
                return NmcliResult(0, "", "")
            raise AssertionError(f"Unexpected call: {args}")

        client = WifiNmcliClient(runner=fake_runner)
        res = self._run(client.connect_wifi("BadNet", password="wrong"))
        self.assertFalse(res["ok"])
        self.assertTrue(res["needs_password"])
        self.assertEqual(deleted, [orphan_uuid])

    def test_hidden_network_add_up_and_cleanup_on_fail(self) -> None:
        hidden_uuid = "12345678-1234-1234-1234-1234567890ab"
        calls: list[list[str]] = []

        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                return NmcliResult(0, "", "")
            if args[:4] == ["connection", "add", "type", "wifi"]:
                self.assertIn("802-11-wireless.hidden", args)
                return NmcliResult(
                    0,
                    f"Connection 'SecretLab' ({hidden_uuid}) successfully added.\n",
                    "",
                )
            if args == ["--wait", "20", "connection", "up", "uuid", hidden_uuid]:
                return NmcliResult(4, "", "Error: Activation failed: authentication timeout")
            if args == ["connection", "delete", "uuid", hidden_uuid]:
                return NmcliResult(0, "", "")
            raise AssertionError(f"Unexpected call: {args}")

        client = WifiNmcliClient(runner=fake_runner)
        res = self._run(client.connect_wifi("SecretLab", password="pw123456", hidden=True))
        self.assertFalse(res["ok"])
        self.assertIn(["connection", "delete", "uuid", hidden_uuid], calls)

    def test_enterprise_8021x_rejected_cleanly(self) -> None:
        async def fail_if_called(args: list[str], _timeout: float) -> NmcliResult:
            raise AssertionError(f"Should not invoke nmcli for explicit 802.1X: {args}")

        client = WifiNmcliClient(runner=fail_if_called)
        res = self._run(client.connect_wifi("UniEduroam", password="abc", security="WPA2 802.1X"))
        self.assertFalse(res["ok"])
        self.assertEqual(res["error_code"], "enterprise_unsupported")
        self.assertIn("802.1X", res["message"])
        self.assertIn("SteamOS", res["message"])

    def test_input_validation_blocks_flag_injection(self) -> None:
        async def fail_if_called(args: list[str], _timeout: float) -> NmcliResult:
            raise AssertionError(f"Should not run nmcli on invalid input: {args}")

        client = WifiNmcliClient(runner=fail_if_called)
        self.assertFalse(self._run(client.connect_saved_uuid("--help"))["ok"])
        self.assertFalse(self._run(client.forget_connection("../bad"))["ok"])
        self.assertFalse(self._run(client.connect_wifi(""))["ok"])
        self.assertFalse(self._run(client.connect_wifi("a" * 33))["ok"])
        self.assertFalse(self._run(client.connect_wifi("Net", password="bad\npw"))["ok"])

    def test_toggle_disconnect_and_forget(self) -> None:
        calls: list[list[str]] = []
        valid_uuid = "abcdef01-2345-6789-abcd-ef0123456789"

        async def fake_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:connected\n", "")
            return NmcliResult(0, "", "")

        client = WifiNmcliClient(runner=fake_runner)
        self.assertTrue(self._run(client.toggle_wifi_radio(False))["ok"])
        self.assertTrue(self._run(client.disconnect_wifi())["ok"])
        self.assertTrue(self._run(client.forget_connection(valid_uuid))["ok"])

        self.assertIn(["radio", "wifi", "off"], calls)
        self.assertIn(["device", "disconnect", "wlan0"], calls)
        self.assertIn(["connection", "delete", "uuid", valid_uuid], calls)

    def test_6ghz_band_boundaries_and_scan_parsing(self) -> None:
        self.assertEqual(parse_frequency_band("5885 MHz"), "5G")
        self.assertEqual(parse_frequency_band("5925 MHz"), "6G")
        self.assertEqual(parse_frequency_band("6115 MHz"), "6G")
        self.assertEqual(parse_frequency_band("7125 MHz"), "6G")
        self.assertEqual(parse_frequency_band("7126 MHz"), "")

        out = "\n".join(
            [
                r" :11\:22\:33\:44\:55\:66:TriBand6E:6:2437 MHz:144 Mbit/s:60:▂▄__:WPA2",
                r" :22\:33\:44\:55\:66\:77:TriBand6E:36:5180 MHz:866 Mbit/s:75:▂▄▆_:WPA2 WPA3",
                r"*:33\:44\:55\:66\:77\:88:TriBand6E:37:6135 MHz:2400 Mbit/s:92:▂▄▆█:WPA3 SAE",
            ]
        )
        nets = parse_wifi_scan_list(out)
        self.assertEqual(len(nets), 1)
        self.assertEqual(nets[0]["band"], "6G")
        self.assertEqual(nets[0]["bands"], ["2.4G", "5G", "6G"])
        self.assertEqual(nets[0]["security_type"], "wpa3")

    def test_wpa3_sae_preserved_on_saved_profile_and_used_for_new_6ghz_and_wpa3(self) -> None:
        # 1. Existing saved profile with key-mgmt=sae and security=None preserves 'sae' on password update
        sae_uuid = "bbbbbbbb-cccc-dddd-eeee-ffffffffffff"
        saved_calls: list[list[str]] = []

        async def fake_saved_runner(args: list[str], _timeout: float) -> NmcliResult:
            saved_calls.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                return NmcliResult(0, f"Home6E:{sae_uuid}:802-11-wireless:1730000000\n", "")
            if args[-1] == sae_uuid and "802-11-wireless.ssid" in args[2]:
                return NmcliResult(
                    0,
                    "802-11-wireless.ssid:Home6E\n"
                    "802-11-wireless.hidden:no\n"
                    "802-11-wireless-security.key-mgmt:sae\n",
                    "",
                )
            if args[:4] == ["connection", "modify", "uuid", sae_uuid]:
                return NmcliResult(0, "", "")
            if args == ["--wait", "20", "connection", "up", "uuid", sae_uuid]:
                return NmcliResult(0, "Connection successfully activated\n", "")
            raise AssertionError(f"Unexpected call: {args}")

        client_saved = WifiNmcliClient(runner=fake_saved_runner)
        res_saved = self._run(client_saved.connect_wifi("Home6E", password="NewSAEPassword", security=None))
        self.assertTrue(res_saved["ok"])
        modify_calls = [c for c in saved_calls if c[:4] == ["connection", "modify", "uuid", sae_uuid]]
        self.assertEqual(len(modify_calls), 1)
        idx_km = modify_calls[0].index("wifi-sec.key-mgmt")
        self.assertEqual(modify_calls[0][idx_km + 1], "sae")

        # 2. Brand-new profile with security=None and cached 6 GHz AP uses wifi-sec.key-mgmt=sae
        new_6g_uuid = "cccccccc-1111-2222-3333-444444444444"
        calls_6g: list[list[str]] = []

        async def fake_6g_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls_6g.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                return NmcliResult(0, "", "")
            if "wifi" in args and "list" in args:
                return NmcliResult(
                    0,
                    r" :AA\:BB\:CC\:DD\:EE\:FF:Wifi6E_AP:37:6115 MHz:2400 Mbit/s:88:▂▄▆█:WPA2" + "\n",
                    "",
                )
            if args[:4] == ["connection", "add", "type", "wifi"]:
                return NmcliResult(0, f"Connection 'Wifi6E_AP' ({new_6g_uuid}) successfully added.\n", "")
            if args == ["--wait", "20", "connection", "up", "uuid", new_6g_uuid]:
                return NmcliResult(0, "Connection successfully activated\n", "")
            raise AssertionError(f"Unexpected call: {args}")

        client_6g = WifiNmcliClient(runner=fake_6g_runner)
        res_6g = self._run(client_6g.connect_wifi("Wifi6E_AP", password="Password6E!", security=None))
        self.assertTrue(res_6g["ok"])
        add_6g = next(c for c in calls_6g if c[:4] == ["connection", "add", "type", "wifi"])
        self.assertEqual(add_6g[add_6g.index("wifi-sec.key-mgmt") + 1], "sae")

        # 3. Brand-new hidden WPA3 network uses wifi-sec.key-mgmt=sae
        hidden_uuid = "dddddddd-1111-2222-3333-444444444444"
        calls_wpa3: list[list[str]] = []

        async def fake_wpa3_runner(args: list[str], _timeout: float) -> NmcliResult:
            calls_wpa3.append(args)
            if args == ["-t", "-f", "DEVICE,TYPE,STATE", "device", "status"]:
                return NmcliResult(0, "wlan0:wifi:disconnected\n", "")
            if args == ["-t", "-f", "NAME,UUID,TYPE,TIMESTAMP", "connection", "show"]:
                return NmcliResult(0, "", "")
            if args[:4] == ["connection", "add", "type", "wifi"]:
                return NmcliResult(0, f"Connection 'HiddenWPA3' ({hidden_uuid}) successfully added.\n", "")
            if args == ["--wait", "20", "connection", "up", "uuid", hidden_uuid]:
                return NmcliResult(0, "Connection successfully activated\n", "")
            raise AssertionError(f"Unexpected call: {args}")

        client_wpa3 = WifiNmcliClient(runner=fake_wpa3_runner)
        res_wpa3 = self._run(
            client_wpa3.connect_wifi("HiddenWPA3", password="SecretWPA3!", hidden=True, security="WPA3 SAE")
        )
        self.assertTrue(res_wpa3["ok"])
        add_wpa3 = next(c for c in calls_wpa3 if c[:4] == ["connection", "add", "type", "wifi"])
        self.assertEqual(add_wpa3[add_wpa3.index("wifi-sec.key-mgmt") + 1], "sae")
        self.assertIn("802-11-wireless.hidden", add_wpa3)


if __name__ == "__main__":
    unittest.main()
