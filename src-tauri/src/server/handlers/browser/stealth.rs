pub fn is_tracker_or_telemetry(url: &reqwest::Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_lowercase();

    const TRACKER_DOMAINS: &[&str] = &[
        "google-analytics.com",
        "analytics.google.com",
        "googletagmanager.com",
        "doubleclick.net",
        "adservice.google.com",
        "pagead2.googlesyndication.com",
        "mc.yandex.ru",
        "metrika.yandex",
        "connect.facebook.net",
        "hotjar.com",
        "amplitude.com",
        "mixpanel.com",
        "fpjs.io",
        "fingerprint.com",
        "criteo.com",
        "taboola.com",
        "outbrain.com",
        "scorecardresearch.com",
        "quantserve.com",
        "clarity.ms",
    ];

    for &tracker in TRACKER_DOMAINS {
        if host == tracker || host.ends_with(&format!(".{}", tracker)) {
            return true;
        }
    }
    false
}

pub fn build_stealth_script(
    final_url: &str,
    server_id: Option<&str>,
    _auth_token: Option<&str>,
) -> String {
    let escaped_url =
        serde_json::to_string(final_url).unwrap_or_else(|_| format!("\"{}\"", final_url));
    let sid_json = server_id
        .map(|s| serde_json::to_string(s).unwrap_or_else(|_| "null".to_string()))
        .unwrap_or_else(|| "null".to_string());
    // Zero token leakage: do not inject secret auth token into web page JS scope
    let token_json = "null".to_string();

    format!(
        r#"<style id="veron-browser-styles">html,body{{scrollbar-width:none!important;-ms-overflow-style:none!important;}}::-webkit-scrollbar{{width:0px!important;height:0px!important;display:none!important;background:transparent!important;}}::-webkit-scrollbar-track,::-webkit-scrollbar-corner{{display:none!important;background:transparent!important;}}</style><script>(function(){{var currentUrl={};var serverId={};var authToken={};var realParent=null;try{{if(window.parent&&window.parent!==window){{realParent=window.parent;}}}}catch(e){{}}try{{Object.defineProperty(window,'top',{{get:function(){{return window;}},configurable:true}});Object.defineProperty(window,'parent',{{get:function(){{return window;}},configurable:true}});Object.defineProperty(window,'frameElement',{{get:function(){{return null;}},configurable:true}});}}catch(e){{}}var nativeFns=typeof WeakSet==='function'?new WeakSet():null;try{{var origToString=Function.prototype.toString;var patchedToString=function(){{if(nativeFns&&nativeFns.has(this)){{var fnName=this.name||'';return 'function '+fnName+'() {{ [native code] }}';}}return origToString.apply(this,arguments);}};if(nativeFns)nativeFns.add(patchedToString);Function.prototype.toString=patchedToString;}}catch(e){{}}var makeNative=function(fn,name){{if(name&&Object.defineProperty){{try{{Object.defineProperty(fn,'name',{{value:name,configurable:true}});}}catch(e){{}}}}if(nativeFns)nativeFns.add(fn);return fn;}};try{{var disableRTC=makeNative(function(){{var err=new Error("WebRTC is disabled for privacy");err.name="NotAllowedError";return Promise.reject(err);}},'createOffer');if(window.RTCPeerConnection){{var fakeRTC=makeNative(function(){{throw new Error("WebRTC disabled");}},'RTCPeerConnection');fakeRTC.prototype.createOffer=disableRTC;fakeRTC.prototype.setLocalDescription=disableRTC;window.RTCPeerConnection=fakeRTC;}}if(window.webkitRTCPeerConnection){{window.webkitRTCPeerConnection=window.RTCPeerConnection;}}if(window.mozRTCPeerConnection){{window.mozRTCPeerConnection=window.RTCPeerConnection;}}}}catch(e){{}}try{{var fakeUA="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";var fakeLangs=Object.freeze(["en-US","en"]);var navProto=window.Navigator?Navigator.prototype:navigator;var defNav=function(prop,fn,name){{Object.defineProperty(navProto,prop,{{get:makeNative(fn,name||('get '+prop)),configurable:true,enumerable:true}});}};defNav('userAgent',function(){{return fakeUA;}});defNav('appVersion',function(){{return fakeUA.replace(/^Mozilla\//,'');}});defNav('platform',function(){{return "Win32";}});defNav('languages',function(){{return fakeLangs;}});defNav('language',function(){{return "en-US";}});defNav('hardwareConcurrency',function(){{return 4;}});defNav('deviceMemory',function(){{return 8;}});defNav('maxTouchPoints',function(){{return 0;}});if(navigator.userAgentData){{var fakeUAData={{brands:[{{brand:"Chromium",version:"128"}},{{brand:"Not;A=Brand",version:"24"}},{{brand:"Google Chrome",version:"128"}}],mobile:false,platform:"Windows",getHighEntropyValues:makeNative(function(){{return Promise.resolve({{architecture:"x86",bitness:"64",brands:this.brands,mobile:false,model:"",platform:"Windows",platformVersion:"15.0.0",uaFullVersion:"128.0.0.0"}});}},'getHighEntropyValues')}};try{{defNav('userAgentData',function(){{return fakeUAData;}});}}catch(e){{}}}}catch(e){{}}try{{var maskWebGL=function(proto){{if(!proto||!proto.getParameter)return;var origGetParam=proto.getParameter;var newGetParam=function(param){{if(param===37445)return "Google Inc. (Intel)";if(param===37446)return "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)";return origGetParam.apply(this,arguments);}};makeNative(newGetParam,'getParameter');proto.getParameter=newGetParam;}};if(window.WebGLRenderingContext)maskWebGL(WebGLRenderingContext.prototype);if(window.WebGL2RenderingContext)maskWebGL(WebGL2RenderingContext.prototype);}}catch(e){{}}try{{if(serverId){{Date.prototype.getTimezoneOffset=makeNative(function(){{return 0;}},'getTimezoneOffset');if(window.Intl&&Intl.DateTimeFormat){{var origDTF=Intl.DateTimeFormat;var fakeDTF=function(locales,options){{var opts=Object.assign({{}},options);if(!opts.timeZone)opts.timeZone="UTC";return new origDTF(locales||"en-US",opts);}};fakeDTF.prototype=origDTF.prototype;fakeDTF.supportedLocalesOf=origDTF.supportedLocalesOf;makeNative(fakeDTF,'DateTimeFormat');window.Intl.DateTimeFormat=fakeDTF;}}}}}}catch(e){{}}try{{if(realParent){{realParent.postMessage({{type:'BROWSER_NAVIGATED',url:currentUrl}},'*');}}}}catch(e){{}}function wrapProxy(t){{if(!t||typeof t!=='string')return t;if(t.startsWith('data:')||t.startsWith('blob:')||t.startsWith('javascript:'))return t;if(t.startsWith('/api/browser/proxy')){{if(!t.includes('url=')){{var qIdx=t.indexOf('?');var q=qIdx!==-1?t.slice(qIdx+1):'';try{{var target=new URL(currentUrl);if(q){{var extra=new URLSearchParams(q);for(var pair of extra.entries()){{target.searchParams.append(pair[0],pair[1]);}}}}var out='/api/browser/proxy?url='+encodeURIComponent(target.href);if(serverId)out+='&server_id='+encodeURIComponent(serverId);if(authToken)out+='&token='+encodeURIComponent(authToken);return out;}}catch(e){{return t;}}}}return t;}}try{{var res=new URL(t,currentUrl).href;var out='/api/browser/proxy?url='+encodeURIComponent(res);if(serverId)out+='&server_id='+encodeURIComponent(serverId);if(authToken)out+='&token='+encodeURIComponent(authToken);return out;}}catch(err){{return t;}}}}try{{var origFetch=window.fetch;if(origFetch){{window.fetch=function(input,init){{if(typeof input==='string'){{input=wrapProxy(input);}}else if(input&&input.url){{input=new Request(wrapProxy(input.url),input);}}return origFetch.call(this,input,init);}};}}}}catch(e){{}}try{{var origOpen=XMLHttpRequest.prototype.open;if(origOpen){{XMLHttpRequest.prototype.open=function(method,url){{var args=Array.prototype.slice.call(arguments);args[1]=wrapProxy(url);return origOpen.apply(this,args);}};}}}}catch(e){{}}try{{window.open=function(url){{if(url){{window.location.href=wrapProxy(url);return window;}}return null;}};}}catch(e){{}}try{{var origPush=history.pushState;var origReplace=history.replaceState;history.pushState=function(state,unused,url){{if(url){{try{{var res=new URL(url,currentUrl).href;currentUrl=res;if(realParent){{realParent.postMessage({{type:'BROWSER_NAVIGATED',url:res}},'*');}}return origPush.call(this,state,unused,wrapProxy(res));}}catch(e){{return;}}}}return origPush.apply(this,arguments);}};history.replaceState=function(state,unused,url){{if(url){{try{{var res=new URL(url,currentUrl).href;currentUrl=res;if(realParent){{realParent.postMessage({{type:'BROWSER_NAVIGATED',url:res}},'*');}}return origReplace.call(this,state,unused,wrapProxy(res));}}catch(e){{return;}}}}return origReplace.apply(this,arguments);}};}}catch(e){{}}document.addEventListener('click',function(e){{var a=e.target.closest('a');if(!a)return;var raw=a.getAttribute('href');if(!raw||raw.startsWith('javascript:')||raw.startsWith('#'))return;try{{var res=new URL(raw,currentUrl).href;e.preventDefault();e.stopPropagation();window.location.href=wrapProxy(res);}}catch(err){{var h=typeof a.href==='string'?a.href:'';if(h&&!h.startsWith('javascript:')&&!h.startsWith('#')){{e.preventDefault();e.stopPropagation();window.location.href=wrapProxy(h);}}}}}},true);document.addEventListener('submit',function(e){{var f=e.target;var method=(f.getAttribute('method')||f.method||'GET').toUpperCase();var act=f.getAttribute('action')||'';if(!act||act==='#'||act==='')act=currentUrl;var targetUrl;try{{targetUrl=new URL(act,currentUrl);}}catch(err){{targetUrl=new URL(currentUrl);}}if(method==='GET'){{e.preventDefault();e.stopPropagation();var fd=new FormData(f);for(var pair of fd.entries()){{targetUrl.searchParams.append(pair[0],pair[1]);}}window.location.href=wrapProxy(targetUrl.href);}}else{{f.action=wrapProxy(targetUrl.href);}}}},true);}})();</script>"#,
        escaped_url, sid_json, token_json
    )
}
