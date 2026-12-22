use almanacc_core::sanitize::{
    RemoteImages::{self, Allow, Block},
    content_security_policy, is_openable, sanitize,
};

fn clean(html: &str) -> String {
    sanitize(html, Allow).html
}

#[test]
fn known_attacks_leave_nothing_active() {
    let attacks = [
        "<script>alert(1)</script>",
        "<SCRIPT SRC=https://evil.test/x.js></SCRIPT>",
        "<scr<script>ipt>alert(1)</scr</script>ipt>",
        "<img src=x onerror=alert(1)>",
        "<img src='https://evil.test/a.png' onload=alert(1)>",
        "<svg onload=alert(1)><script>alert(1)</script></svg>",
        "<svg><animate onbegin=alert(1) attributeName=x dur=1s>",
        "<svg><a xlink:href='javascript:alert(1)'><text>x</text></a></svg>",
        "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
        "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
        "<a href='javascript:alert(1)'>x</a>",
        "<a href='java&#x0A;script:alert(1)'>x</a>",
        "<a href=' &#14; javascript:alert(1)'>x</a>",
        "<a href='data:text/html,<script>alert(1)</script>'>x</a>",
        "<a href='vbscript:msgbox(1)'>x</a>",
        "<a href='tauri://localhost/'>x</a>",
        "<a href='file:///etc/passwd'>x</a>",
        "<img src='data:image/svg+xml;base64,PHN2Zy8+'>",
        "<iframe src='https://evil.test'></iframe>",
        "<iframe srcdoc='<script>alert(1)</script>'></iframe>",
        "<object data='https://evil.test'></object><embed src='https://evil.test'>",
        "<form action='https://evil.test'><input name=password><button>Go</button></form>",
        "<meta http-equiv=refresh content='0;url=https://evil.test'>",
        "<base href='https://evil.test/'>",
        "<link rel=stylesheet href='https://evil.test/x.css'>",
        "<style>@import 'https://evil.test/x.css'; body{background:url(https://evil.test)}</style>",
        "<div style='background:url(https://evil.test/a)'>x</div>",
        "<div style='background-image:url(https://evil.test/a);list-style:url(https://evil.test/b)'>x</div>",
        "<div style='position:fixed;inset:0;z-index:9'>x</div>",
        "<div style='width:expression(alert(1));behavior:url(x)'>x</div>",
        "<div style='width:url(https://evil.test/a);height:u\\72l(https://evil.test/a)'>x</div>",
        "<table background='https://evil.test/a'><tr><td>x</td></tr></table>",
        "<video poster='https://evil.test/a' src='https://evil.test/b'></video><audio src='https://evil.test/c'>",
        "<img srcset='https://evil.test/a 1x' src='//evil.test/b'>",
        "<blockquote cite='https://evil.test/a'>x</blockquote>",
    ];
    let forbidden = [
        "<script",
        "<svg",
        "<math",
        "<iframe",
        "<object",
        "<embed",
        "<form",
        "<input",
        "<button",
        "<meta",
        "<base",
        "<link",
        "<style",
        "<video",
        "<audio",
        " onerror=",
        " onload=",
        " onbegin=",
        "javascript:",
        "vbscript:",
        "tauri:",
        "file:",
        "data:text",
        "svg+xml",
        "srcdoc",
        "srcset",
        "poster",
        "cite=",
        "url(",
        "position",
        "expression",
        "behavior",
        "background=",
    ];
    for attack in attacks {
        // Escaped text is harmless, so only look at what a browser would parse as markup.
        let result = clean(attack).to_lowercase();
        for word in forbidden {
            assert!(
                !result.contains(word),
                "{word:?} survived\n in: {attack}\nout: {result}"
            );
        }
    }
}

#[test]
fn cleaning_twice_changes_nothing() {
    for html in [
        "<p style='color:red'>a &lt;script&gt; b</p>",
        "<table><tr><td><a href='https://example.com/?a=1&b=2'>x</a></table>",
        "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
        "<math><mi//xlink:href=\"data:x,<script>alert(4)</script>\">",
    ] {
        let once = clean(html);
        assert_eq!(clean(&once), once);
    }
}

#[test]
fn normal_formatting_survives() {
    let result = clean(
        "<table width=600 bgcolor='#ffffff'><tr><td style='color:#333;padding:8px;border-color:rgb(1, 2, 3)'>\
         <b>Hi</b> <a href='https://example.com/a'>link</a></td></tr></table>",
    );
    for expected in [
        "width=\"600\"",
        "bgcolor=\"#ffffff\"",
        "color:#333",
        "padding:8px",
        "<b>Hi</b>",
    ] {
        assert!(result.contains(expected), "{expected} missing in {result}");
    }
    assert!(result.contains("href=\"https://example.com/a\""));
    assert!(result.contains("target=\"_blank\""));
    assert!(result.contains("rel=\"noopener noreferrer\""));
}

#[test]
fn remote_images_are_blocked_and_counted() {
    let html = "<img src='https://a.test/1.png'><img src='HTTP://a.test/2.png'>\
                <img src='data:image/png;base64,AAAA'>";
    let blocked = sanitize(html, Block);
    assert_eq!(blocked.blocked_images, 2);
    assert!(!blocked.html.to_lowercase().contains("a.test"));
    assert!(blocked.html.contains("data:image/png;base64,AAAA"));

    let allowed = sanitize(html, Allow);
    assert_eq!(allowed.blocked_images, 0);
    assert!(allowed.html.contains("https://a.test/1.png"));
}

#[test]
fn policy_never_allows_scripts() {
    for images in [RemoteImages::Block, RemoteImages::Allow] {
        let policy = content_security_policy(images, "allow-popups");
        assert!(policy.starts_with("default-src 'none';"));
        for word in ["script-src", "connect-src", "frame-src"] {
            assert!(!policy.contains(word), "{word}");
        }
    }
    assert!(!content_security_policy(Block, "").contains("http"));
}

#[test]
fn only_web_and_mail_links_open() {
    for url in [
        "https://example.com",
        "HTTP://example.com",
        "mailto:a@example.com",
    ] {
        assert!(is_openable(url), "{url}");
    }
    for url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "tauri://localhost",
        "tel:1",
        "é",
        "",
    ] {
        assert!(!is_openable(url), "{url}");
    }
}
