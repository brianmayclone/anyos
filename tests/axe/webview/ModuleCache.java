package org.anyos.test.webview;

/** Two script elements with the same module URL in one document. */
public class ModuleCache extends Broker {
    private static String script(int index) {
        return "<script type='module' src='cache/main.js'"
                + " onload='done(" + index + ",1)' onerror='done(" + index + ",-1)'></script>";
    }

    @Override protected String expected() { return "1/1/1/1/42"; }

    @Override protected String document() {
        return "<!doctype html><p>Pending</p><script>"
                + "window.events=[0,0];window.runs=0;window.parts=0;window.result=0;"
                + "function done(i,value){var p=document.querySelector('p');"
                + "if(p.textContent==='Duplicate')return;"
                + "if(window.events[i]!==0){p.textContent='Duplicate';return;}"
                + "window.events[i]=value;var a=window.events[0],b=window.events[1];"
                + "if(a===0||b===0)return;"
                + "p.textContent=(a===-1&&b===-1&&window.runs===0&&window.parts===0)"
                + "?'Rejected':a+'/'+b+'/'+window.runs+'/'+window.parts+'/'+window.result;}"
                + "</script>" + script(0) + script(1);
    }
}
