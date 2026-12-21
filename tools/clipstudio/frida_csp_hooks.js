// Frida template for CSP (libClipStudioPaint.so).
// Hooks the two JNI entry points whose addresses were recovered with nm -D.
// Run: frida -U -f jp.co.celsys.clipstudiopaint.galaxystore -l frida_csp_hooks.js
// or attach: frida -U com.celsys... -l frida_csp_hooks.js

const mod = "libClipStudioPaint.so";

function hook(exportName) {
  const addr = Module.findExportByName(mod, exportName);
  if (!addr) {
    console.log("not found: " + exportName);
    return;
  }
  Interceptor.attach(addr, {
    onEnter: function (args) {
      this.t0 = Date.now();
      console.log(exportName + " enter");
    },
    onLeave: function (retval) {
      console.log(exportName + " leave, ms=" + (Date.now() - this.t0));
    }
  });
  console.log("hooked " + exportName + " @ " + addr);
}

hook("Java_com_celsys_pwlegacyandroidhelpers_PWLegacyJniCustomComponentCallbacksBridgeAndroid_onNdkTrimMemory");
hook("Java_com_celsys_pwlegacyandroidhelpers_PWLegacyJniScheduledTimerAndroid_onNdkScheduledTimerPeriodicEvent");
