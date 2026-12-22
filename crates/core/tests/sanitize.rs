use almanacc_core::sanitize::{
    Layout,
    RemoteImages::{self, Allow, Block},
    content_security_policy, is_openable, mark_misleading_links, sanitize, sanitize_for,
};

fn clean(html: &str) -> String {
    sanitize(html, Allow, None).html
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
    let blocked = sanitize(html, Block, None);
    assert_eq!(blocked.blocked_images, 2);
    assert!(!blocked.html.to_lowercase().contains("a.test"));
    assert!(blocked.html.contains("data:image/png;base64,AAAA"));

    let allowed = sanitize(html, Allow, None);
    assert_eq!(allowed.blocked_images, 0);
    assert!(allowed.html.contains("https://a.test/1.png"));
}

#[test]
fn policy_never_allows_scripts() {
    for images in [RemoteImages::Block, RemoteImages::Allow] {
        let policy = content_security_policy(images, "allow-popups", "mail:");
        assert!(policy.starts_with("default-src 'none';"));
        for word in ["script-src", "connect-src", "frame-src"] {
            assert!(!policy.contains(word), "{word}");
        }
    }
    assert!(!content_security_policy(Block, "", "mail:").contains("http"));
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

#[test]
fn images_of_the_message_itself_get_a_local_address() {
    let html = "<img src=\"cid:a/../b?c@x\"><img src='CID:plain'>";
    assert_eq!(sanitize(html, Block, None).html.matches("src").count(), 0);
    let shown = sanitize(html, Block, Some("mail://localhost/7/"));
    assert_eq!(shown.blocked_images, 0);
    assert!(
        shown
            .html
            .contains("mail://localhost/7/a%2F%2E%2E%2Fb%3Fc%40x")
    );
    assert!(shown.html.contains("mail://localhost/7/plain"));
}

#[test]
fn links_that_name_another_site_are_marked() {
    let marked = |html: &str| mark_misleading_links(&clean(html)).contains("data-leads-to");
    for html in [
        "<a href='https://evil.test/x'>https://bank.example/login</a>",
        "<a href='https://evil.test'><b>www.bank.example</b></a>",
        "<a href='https://bank.example.evil.test'>bank.example</a>",
        "<a href='https://bank.example@evil.test/'>bank.example</a>",
    ] {
        assert!(marked(html), "{html}");
    }
    for html in [
        "<a href='https://www.bank.example/x'>bank.example</a>",
        "<a href='https://login.bank.example/'>https://bank.example</a>",
        "<a href='https://evil.test'>Click here</a>",
        "<a href='https://files.example/1'>report.pdf</a>",
        "<a href='mailto:a@b.example'>a@b.example</a>",
        "<p>bank.example</p>",
    ] {
        assert!(!marked(html), "{html}");
    }
    // A sender cannot write the mark itself, and nothing else changes.
    let html = clean("<p>a</p><a data-leads-to='bank.example' href='https://e.test'>b</a><p>c</p>");
    assert_eq!(mark_misleading_links(&html), html);
    assert!(!html.contains("data-leads-to"));
}

#[test]
fn the_title_of_the_page_is_not_shown() {
    let html = "<html><head><title>{{subject}}</title></head><body><p>Hello</p></body></html>";
    assert_eq!(clean(html), "<p>Hello</p>");
}

#[test]
fn wide_messages_shrink_on_a_phone() {
    let narrow = |html: &str| sanitize_for(html, Allow, None, Layout::Narrow).html;
    let table = "<table width='640'><tbody><tr><td width='600' style='width:600px;padding:110px 75px'>a</td>\
                 <td width='40' style='padding:8px'>b</td></tr></tbody></table>";
    let html = narrow(table);
    assert!(html.contains("<table width=\"100%\">"), "{html}");
    assert!(html.contains("padding:32px 16px 32px 16px"), "{html}");
    assert!(!html.contains("600"), "{html}");
    assert!(html.contains("width=\"40\""), "{html}");
    assert!(clean(table).contains("110px 75px"));
    // Shrinking must not bring back what the sanitizer removed.
    let html =
        narrow("<div style='min-width:900px;width:url(https://evil.test);color:red'>a</div>");
    assert!(!html.contains("900") && !html.contains("evil"), "{html}");
    assert!(html.contains("color:red"), "{html}");
}
