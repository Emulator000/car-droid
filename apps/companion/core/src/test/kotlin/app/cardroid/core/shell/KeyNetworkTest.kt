// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.shell

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Test

class KeyNetworkTest {
    // Shaped like `dumpsys connectivity` on a recent Android version; every value made up.
    private val home = "  NetworkAgentInfo{network{530}  handle{2276336072717}  ni{WIFI CONNECTED extra: } " +
        "lp{{InterfaceName: wlan0 LinkAddresses: [ 10.1.0.20/24 ] ServerAddress: /10.1.0.1 Routes: [ 10.1.0.0/24 -> 0.0.0.0 wlan0 mtu 0,0.0.0.0/0 -> 10.1.0.1 wlan0 mtu 0 ]}}  " +
        "nc{[ Transports: WIFI Capabilities: INTERNET&NOT_RESTRICTED&VALIDATED Specifier: <WifiNetworkAgentSpecifier [SSID=\"Home\", mMatchLocalOnlySpecifiers=false]> Uid: 1000]}}"
    private val key = "  NetworkAgentInfo{network{535}  handle{2297810909197}  ni{WIFI CONNECTED extra: } " +
        "lp{{InterfaceName: wlan1 LinkAddresses: [ 10.2.0.102/24 ] DnsAddresses: [ ] ServerAddress: /10.2.0.101 Routes: [ 10.2.0.0/24 -> 0.0.0.0 wlan1 mtu 0 ]}}  " +
        "nc{[ Transports: WIFI Capabilities: NOT_RESTRICTED&TRUSTED Specifier: <WifiNetworkAgentSpecifier [SSID=\"AnyKey-0000\", mMatchLocalOnlySpecifiers=true]> " +
        "TransportInfo: <Requesting package name: com.google.android.projection.gearhead> Uid: 10225 OwnerUid: 10225]}}"
    private val mobile = "  NetworkAgentInfo{network{277}  handle{1193111638029}  ni{MOBILE[LTE] CONNECTED extra: ims} " +
        "lp{{InterfaceName: rmnet_data0 Routes: [ 0.0.0.0/0 -> 0.0.0.0 rmnet_data0 mtu 0 ]}}  nc{[ Transports: CELLULAR ]}}"

    @Test
    fun finds_android_autos_link_to_the_key_beside_home_wifi() {
        assertEquals(KeyNetwork(2297810909197, "10.2.0.101"), keyNetworkOf(listOf(mobile, home, key).joinToString("\n")))
    }

    @Test
    fun an_ordinary_wifi_or_mobile_data_is_never_the_key() {
        assertNull(keyNetworkOf(listOf(mobile, home).joinToString("\n")))
    }

    @Test
    fun a_local_link_with_internet_is_not_the_key() {
        val withRoute = key.replace("Routes: [ 10.2.0.0/24", "Routes: [ 0.0.0.0/0 -> 10.2.0.101 wlan1 mtu 0,10.2.0.0/24")
        assertNull(keyNetworkOf(withRoute))
    }
}
