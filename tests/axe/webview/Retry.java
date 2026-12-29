package org.anyos.test.webview;

/** Retry a temporary HTTP failure once in the same document. */
public class Retry extends Broker {
    @Override protected String expected() { return "503/200/sample"; }

    @Override protected String document() {
        return "<!doctype html><p>Pending</p><script>"
                + "var p=document.querySelector('p');"
                + "function failed(){p.textContent='Rejected';}"
                + "fetch('retry').then(function(first){"
                + "if(first.status!==503){p.textContent='Expected 503';return;}"
                + "fetch('retry').then(function(second){"
                + "second.text().then(function(text){"
                + "p.textContent=first.status+'/'+second.status+'/'+text;"
                + "},failed);},failed);},failed);</script>";
    }
}
