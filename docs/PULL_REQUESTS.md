# Pull requests in this fork

Written by other people and brought into this fork. Most keep their author in the commit
history. What was fixed besides these is in the [release notes](../RELEASE_NOTES.md), and by
issue in [What is and is not fixed](STATUS.md). Counted on 2027-01-02.

## From wez/govee2mqtt

32 pull requests that were not merged there. Most were adapted to fit the rest.

| Pull request | By | What it brings |
|---|---|---|
| [#595](https://github.com/wez/govee2mqtt/pull/595) | [rutalreja-deloitte](https://github.com/rutalreja-deloitte) | H61A9 |
| [#645](https://github.com/wez/govee2mqtt/pull/645) | [Raul-7-7](https://github.com/Raul-7-7) | Option names that Govee translates, which stopped the H66A1 |
| [#648](https://github.com/wez/govee2mqtt/pull/648) | [jj33](https://github.com/jj33) | Air quality monitors H5140 and H5106 |
| [#662](https://github.com/wez/govee2mqtt/pull/662) | [adaofeliz](https://github.com/adaofeliz) | Options to hide or filter the effect lists |
| [#663](https://github.com/wez/govee2mqtt/pull/663) | [jasonjrowe](https://github.com/jasonjrowe) | Lights without color modes, which Home Assistant refused |
| [#676](https://github.com/wez/govee2mqtt/pull/676) | [aserper](https://github.com/aserper) | Segment commands that do not wait for a poll |
| [#687](https://github.com/wez/govee2mqtt/pull/687) | [hartmood](https://github.com/hartmood) | A limit on how long connecting to the MQTT broker may take |
| [#690](https://github.com/wez/govee2mqtt/pull/690) | [kencarsick](https://github.com/kencarsick) | Video mode of the H6098 |
| [#693](https://github.com/wez/govee2mqtt/pull/693) | [ggiesen](https://github.com/ggiesen) | Device events, such as "water empty" |
| [#697](https://github.com/wez/govee2mqtt/pull/697) | [fpedrei](https://github.com/fpedrei) | The web page's address and port as a setting |
| [#698](https://github.com/wez/govee2mqtt/pull/698) | [Kuro4S](https://github.com/Kuro4S) | Fan speed of the H1310 |
| [#703](https://github.com/wez/govee2mqtt/pull/703) | [nickgreenway](https://github.com/nickgreenway) | Carrying on when the cache cannot be written |
| [#704](https://github.com/wez/govee2mqtt/pull/704) | [peas](https://github.com/peas) | A device's work mode, from its own reports |
| [#711](https://github.com/wez/govee2mqtt/pull/711) | [carloscae](https://github.com/carloscae) | One re-registration when Home Assistant restarts, not two |
| [#715](https://github.com/wez/govee2mqtt/pull/715) | [danieldubrovski](https://github.com/danieldubrovski) | Main light and halo of the H1270, one by one |
| [#716](https://github.com/wez/govee2mqtt/pull/716) | [knows-cloud](https://github.com/knows-cloud) | Scenes that did nothing, on the H6022 and others |
| [#717](https://github.com/wez/govee2mqtt/pull/717) | [snoack](https://github.com/snoack) | Energy monitoring of the H5086 plug |
| [#718](https://github.com/wez/govee2mqtt/pull/718) | [snoack](https://github.com/snoack) | The Offline status |
| [#720](https://github.com/wez/govee2mqtt/pull/720) | [nathang21](https://github.com/nathang21) | Entities that stayed unavailable after Home Assistant restarted |
| [#723](https://github.com/wez/govee2mqtt/pull/723) | [paulsmitz1](https://github.com/paulsmitz1) | The connection to AWS IoT coming back by itself |
| [#724](https://github.com/wez/govee2mqtt/pull/724) | [Numline1](https://github.com/Numline1) | Effect Speed |
| [#726](https://github.com/wez/govee2mqtt/pull/726) | [jacobhausler](https://github.com/jacobhausler) | Fades (`transition`) |
| [#730](https://github.com/wez/govee2mqtt/pull/730) | [PKizzle](https://github.com/PKizzle) | A restart when the MQTT broker stays away |
| [#734](https://github.com/wez/govee2mqtt/pull/734) | [DaveBKC](https://github.com/DaveBKC) | Kettle sensors |
| [#739](https://github.com/wez/govee2mqtt/pull/739) | [UPEngineer](https://github.com/UPEngineer) | Tap-to-Run shortcuts that did not load |
| [#743](https://github.com/wez/govee2mqtt/pull/743) | [abhishekgovande](https://github.com/abhishekgovande) | Color temperature ranges from Govee's own data |
| [#751](https://github.com/wez/govee2mqtt/pull/751) | [TBE4034](https://github.com/TBE4034) | H605C |
| [#752](https://github.com/wez/govee2mqtt/pull/752) | [pixelowaty](https://github.com/pixelowaty) | Segments of the H6061 and H6066 over the LAN |
| [#754](https://github.com/wez/govee2mqtt/pull/754) | [smint86](https://github.com/smint86) | Scenes over the LAN first, or only there (in part) |
| [#757](https://github.com/wez/govee2mqtt/pull/757) | [logicallyincorrect](https://github.com/logicallyincorrect) | White of the H60A6 |
| [#772](https://github.com/wez/govee2mqtt/pull/772) | [AnthonyJZuniga](https://github.com/AnthonyJZuniga) | Tap-to-Run shortcuts that ran only once (in part) |
| [#773](https://github.com/wez/govee2mqtt/pull/773) | [AnthonyJZuniga](https://github.com/AnthonyJZuniga) | DreamView steps in Tap-to-Run shortcuts |

Two more were solved here in another way:
[#736](https://github.com/wez/govee2mqtt/pull/736) by [maxfield-allison](https://github.com/maxfield-allison), starting while Govee is down, and
[#761](https://github.com/wez/govee2mqtt/pull/761) by [dchadd427](https://github.com/dchadd427), groups that stopped the start.

## Sent to this fork

51 pull requests, under the titles that their authors gave them.

| Pull request | By | Title |
|---|---|---|
| [#2](https://github.com/fleshinachair/govee2mqtt-revived/pull/2) | [peas](https://github.com/peas) | Keep the account login across Purge Caches |
| [#3](https://github.com/fleshinachair/govee2mqtt-revived/pull/3) | [peas](https://github.com/peas) | Add quirks for H6020, H607C, H60B2, H7025 and H8057 |
| [#4](https://github.com/fleshinachair/govee2mqtt-revived/pull/4) | [peas](https://github.com/peas) | Field notes from a long-running 2FA and LAN install |
| [#5](https://github.com/fleshinachair/govee2mqtt-revived/pull/5) | [peas](https://github.com/peas) | Send H607C and H60B0 scene parameters the way the lamps expect |
| [#6](https://github.com/fleshinachair/govee2mqtt-revived/pull/6) | [peas](https://github.com/peas) | Music palette profiles for the H60B2 |
| [#7](https://github.com/fleshinachair/govee2mqtt-revived/pull/7) | [erikpendragon](https://github.com/erikpendragon) | H706A/B/C: local per-group and per-light control; fix cloud power toggle flipping back |
| [#8](https://github.com/fleshinachair/govee2mqtt-revived/pull/8) | [peas](https://github.com/peas) | Set-music-palette: the fragmented a3 dialect of the H7025, H61E5 and H8057 |
| [#9](https://github.com/fleshinachair/govee2mqtt-revived/pull/9) | [wi1k1n](https://github.com/wi1k1n) | Add local LAN RGBIC segment control, zone/gradient toggles, and hardware settings |
| [#15](https://github.com/fleshinachair/govee2mqtt-revived/pull/15) | [wi1k1n](https://github.com/wi1k1n) | Add H2800 quirk, local LAN RGBIC segments, 3-zone and gradient toggles |
| [#17](https://github.com/fleshinachair/govee2mqtt-revived/pull/17) | [peas](https://github.com/peas) | Wait a moment between the LAN power-on and the colour on lamps that drop it (H607C, H60B0, H60B2) |
| [#18](https://github.com/fleshinachair/govee2mqtt-revived/pull/18) | [wi1k1n](https://github.com/wi1k1n) | Add hardware settings and mmWave radar controls with IoT sync |
| [#19](https://github.com/fleshinachair/govee2mqtt-revived/pull/19) | [infy1995](https://github.com/infy1995) | Show the scene picked in the Govee app |
| [#20](https://github.com/fleshinachair/govee2mqtt-revived/pull/20) | [infy1995](https://github.com/infy1995) | Enter the verification code on the web page, with no restart |
| [#21](https://github.com/fleshinachair/govee2mqtt-revived/pull/21) | [infy1995](https://github.com/infy1995) | Name the scene with code 0 when it is picked in the Govee app |
| [#22](https://github.com/fleshinachair/govee2mqtt-revived/pull/22) | [infy1995](https://github.com/infy1995) | Send the H2800 its scene parameters unchanged over LAN |
| [#23](https://github.com/fleshinachair/govee2mqtt-revived/pull/23) | [infy1995](https://github.com/infy1995) | Read the H2800's per-segment colours from its status reports |
| [#27](https://github.com/fleshinachair/govee2mqtt-revived/pull/27) | [danieldubrovski](https://github.com/danieldubrovski) | Stop the H1270 main and halo switches flipping back after a command |
| [#28](https://github.com/fleshinachair/govee2mqtt-revived/pull/28) | [Locoxella](https://github.com/Locoxella) | Add H6054 camera Video Mode switch with hardware-captured frame |
| [#29](https://github.com/fleshinachair/govee2mqtt-revived/pull/29) | [infy1995](https://github.com/infy1995) | Ambient, Wall and Desk lights for the H2800 |
| [#30](https://github.com/fleshinachair/govee2mqtt-revived/pull/30) | [infy1995](https://github.com/infy1995) | Restart the scene after an H2800 desk light change |
| [#31](https://github.com/fleshinachair/govee2mqtt-revived/pull/31) | [infy1995](https://github.com/infy1995) | Send H2800 scenes over LAN first |
| [#32](https://github.com/fleshinachair/govee2mqtt-revived/pull/32) | [infy1995](https://github.com/infy1995) | Offer a scene variant once, under the Platform API's name |
| [#33](https://github.com/fleshinachair/govee2mqtt-revived/pull/33) | [infy1995](https://github.com/infy1995) | Send rgb with a Music effect when the device requires it |
| [#34](https://github.com/fleshinachair/govee2mqtt-revived/pull/34) | [infy1995](https://github.com/infy1995) | Name the music style a light reports |
| [#35](https://github.com/fleshinachair/govee2mqtt-revived/pull/35) | [infy1995](https://github.com/infy1995) | Switch H2800 music styles over LAN, with a live sensitivity |
| [#36](https://github.com/fleshinachair/govee2mqtt-revived/pull/36) | [infy1995](https://github.com/infy1995) | Fill the Music Sensitivity entity from the H2800's own report |
| [#37](https://github.com/fleshinachair/govee2mqtt-revived/pull/37) | [infy1995](https://github.com/infy1995) | Restart a music style after an H2800 desk light change |
| [#38](https://github.com/fleshinachair/govee2mqtt-revived/pull/38) | [infy1995](https://github.com/infy1995) | Read the H2800 desk colour temperature from the lamp's report |
| [#39](https://github.com/fleshinachair/govee2mqtt-revived/pull/39) | [infy1995](https://github.com/infy1995) | Ask an H2800 for its gradient state while a scene plays |
| [#48](https://github.com/fleshinachair/govee2mqtt-revived/pull/48) | [LiveForToday](https://github.com/LiveForToday) | Control the H6052 over the Platform API when it has no LAN |
| [#49](https://github.com/fleshinachair/govee2mqtt-revived/pull/49) | [infy1995](https://github.com/infy1995) | One coder for the segment group frames and the Govee whites |
| [#50](https://github.com/fleshinachair/govee2mqtt-revived/pull/50) | [infy1995](https://github.com/infy1995) | Frame a scene by its sceneType when its model has no rule |
| [#52](https://github.com/fleshinachair/govee2mqtt-revived/pull/52) | [kaisengit](https://github.com/kaisengit) | The Gradient switch for the H16B0 |
| [#62](https://github.com/fleshinachair/govee2mqtt-revived/pull/62) | [kaisengit](https://github.com/kaisengit) | The ripple flow rate of the H60B0 |
| [#63](https://github.com/fleshinachair/govee2mqtt-revived/pull/63) | [kaisengit](https://github.com/kaisengit) | The 17 segments of the H16B0 as experimental part lights |
| [#64](https://github.com/fleshinachair/govee2mqtt-revived/pull/64) | [kaisengit](https://github.com/kaisengit) | The Vibrant effect of the H16B0, experimental |
| [#66](https://github.com/fleshinachair/govee2mqtt-revived/pull/66) | [kaisengit](https://github.com/kaisengit) | Number the bar segments of the H16B0 from the top |
| [#67](https://github.com/fleshinachair/govee2mqtt-revived/pull/67) | [kaisengit](https://github.com/kaisengit) | How the LAN packets of a lamp are found, with a probe library and a skill |
| [#72](https://github.com/fleshinachair/govee2mqtt-revived/pull/72) | [Wueschli](https://github.com/Wueschli) | Start the ripple light of the H60B0 with LAN scenes |
| [#74](https://github.com/fleshinachair/govee2mqtt-revived/pull/74) | [mnbf9rca](https://github.com/mnbf9rca) | Let lights borrow scenes from other models over LAN |
| [#75](https://github.com/fleshinachair/govee2mqtt-revived/pull/75) | [mnbf9rca](https://github.com/mnbf9rca) | Fix H619A and H619C power reporting and set scene brightness before explicit LAN power-on |
| [#76](https://github.com/fleshinachair/govee2mqtt-revived/pull/76) | [mnbf9rca](https://github.com/mnbf9rca) | Update nine locked dependencies to clear published advisories |
| [#77](https://github.com/fleshinachair/govee2mqtt-revived/pull/77) | [mnbf9rca](https://github.com/mnbf9rca) | Replace sqlite-cache with rusqlite to clear RUSTSEC-2026-0459 |
| [#78](https://github.com/fleshinachair/govee2mqtt-revived/pull/78) | [mnbf9rca](https://github.com/mnbf9rca) | Run cargo audit on pull requests |
| [#82](https://github.com/fleshinachair/govee2mqtt-revived/pull/82) | [skwash](https://github.com/skwash) | H1310 and H1370 ceiling fans: state from AWS IoT and fan speed |
| [#83](https://github.com/fleshinachair/govee2mqtt-revived/pull/83) | [skwash](https://github.com/skwash) | H7129 purifier: nightlight, work mode and PM2.5 (stacked on #82) |
| [#85](https://github.com/fleshinachair/govee2mqtt-revived/pull/85) | [brianegge](https://github.com/brianegge) | Ask an H6602 for its scene once a minute |
| [#89](https://github.com/fleshinachair/govee2mqtt-revived/pull/89) | [brianegge](https://github.com/brianegge) | Set the segments of an H61A2 over the LAN |
| [#90](https://github.com/fleshinachair/govee2mqtt-revived/pull/90) | [brianegge](https://github.com/brianegge) | Switch the left and right bar of an H6046 one by one |
| [#95](https://github.com/fleshinachair/govee2mqtt-revived/pull/95) | [MatrixJson](https://github.com/MatrixJson) | Expose H1310 and H1370 ceiling fans as Home Assistant fan entities |
| [#96](https://github.com/fleshinachair/govee2mqtt-revived/pull/96) | [MatrixJson](https://github.com/MatrixJson) | Keep a ceiling fan's speeds out of its light's effects |

## Through govee2mqtt-extended

[Florian Horner's fork](https://github.com/florianhorner/govee2mqtt-extended) is where the
sign-in with two-step verification, the fan entities, the scene controls and much more come
from. See the [release notes](../RELEASE_NOTES.md#brought-in-from-govee2mqtt-extended) and the
[credits](../README.md#credits).
