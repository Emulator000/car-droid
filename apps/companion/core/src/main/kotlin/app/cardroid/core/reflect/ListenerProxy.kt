// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.core.reflect

import java.lang.reflect.Proxy

/**
 * An implementation of the listener interface [iface] (a hidden framework one, reached by
 * reflection) whose calls go to [onCall] with the method's name and arguments. `hashCode`,
 * `equals` and `toString` answer as an identity object would, since the framework keeps
 * listeners in maps; a proxy answering them with null throws there. [iface]'s own methods
 * must return nothing.
 */
fun listenerProxy(iface: Class<*>, onCall: (name: String, args: Array<Any?>) -> Unit): Any {
    lateinit var self: Any
    self = Proxy.newProxyInstance(iface.classLoader, arrayOf(iface)) { _, method, args ->
        when (method.name) {
            "hashCode" if method.parameterCount == 0 -> System.identityHashCode(self)
            "equals" if method.parameterCount == 1 -> self === args?.get(0)
            "toString" if method.parameterCount == 0 -> "${iface.simpleName}@${Integer.toHexString(System.identityHashCode(self))}"
            else -> {
                onCall(method.name, args ?: emptyArray())
                null
            }
        }
    }
    return self
}
