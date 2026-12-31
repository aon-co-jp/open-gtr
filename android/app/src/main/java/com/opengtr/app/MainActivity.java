package com.opengtr.app;

import android.app.Activity;
import android.content.ContentValues;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Base64;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import java.io.File;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.util.Collections;
import org.json.JSONObject;

/** Shows open-gtr.com, with file attachment and saving of downloads. */
public class MainActivity extends Activity {
    private static final String HOST = "open-gtr.com";
    private static final int PICK = 1;
    private WebView web;
    private ValueCallback<Uri[]> picking;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        web = new WebView(this);
        setContentView(web);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                Uri url = request.getUrl();
                if (!request.isForMainFrame() || ours(url)) return false;
                if ("https".equals(url.getScheme())) {
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, url));
                    } catch (RuntimeException e) {
                        toast("ブラウザがありません / No browser");
                    }
                }
                return true;
            }
        });
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (picking != null) picking.onReceiveValue(null);
                picking = callback;
                try {
                    startActivityForResult(params.createIntent(), PICK);
                } catch (RuntimeException e) {
                    picking = null;
                    return false;
                }
                return true;
            }
        });
        // Only our own origin gets this object; the sandboxed animation frame does not.
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            WebViewCompat.addWebMessageListener(web, "GtrAndroid", Collections.singleton("https://" + HOST),
                    (view, message, origin, isMainFrame, reply) -> {
                        if (isMainFrame) save(message.getData());
                    });
        }
        web.loadUrl("https://" + HOST + "/");
    }

    private static boolean ours(Uri url) {
        return "https".equals(url.getScheme()) && HOST.equals(url.getHost());
    }

    private void save(String json) {
        try {
            JSONObject o = new JSONObject(json);
            String name = o.getString("name").replaceAll("[^A-Za-z0-9._-]", "_");
            byte[] data = Base64.decode(o.getString("data"), Base64.DEFAULT);
            if (Build.VERSION.SDK_INT >= 29) {
                ContentValues values = new ContentValues();
                values.put(MediaStore.Downloads.DISPLAY_NAME, name);
                Uri item = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
                try (OutputStream out = getContentResolver().openOutputStream(item)) {
                    out.write(data);
                }
                toast("ダウンロードに保存しました / Saved to Downloads: " + name);
            } else {
                File file = new File(getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), name);
                try (OutputStream out = new FileOutputStream(file)) {
                    out.write(data);
                }
                toast("保存しました / Saved: " + file);
            }
        } catch (Exception e) {
            toast("保存できませんでした / Could not save");
        }
    }

    private void toast(String text) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show();
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == PICK && picking != null) {
            picking.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data));
            picking = null;
        }
    }

    @Override
    public void onBackPressed() {
        if (web.canGoBack()) web.goBack();
        else super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        web.destroy();
        super.onDestroy();
    }
}
