use htmd::element_handler::{HandlerResult, Handlers};
use markup5ever_rcdom::{Node, NodeData};
use pulldown_cmark::{html, CowStr, Event, Options, Parser, Tag, TagEnd};

fn has_class(element: &htmd::Element, class: &str) -> bool {
    element.attrs.iter().any(|a| {
        a.name.local.as_ref() == "class"
            && a.value.split_ascii_whitespace().any(|value| value == class)
    })
}

fn code_text(node: &Node, text: &mut String) {
    match &node.data {
        NodeData::Text { contents } => text.push_str(&contents.borrow().replace('\u{a0}', " ")),
        NodeData::Element { name, .. } if name.local.as_ref() == "br" => text.push('\n'),
        NodeData::Element { name, .. }
            if !matches!(name.local.as_ref(), "style" | "script" | "template") =>
        {
            for child in node.children.borrow().iter() {
                code_text(child, text);
            }
        }
        _ => {}
    }
}

fn fenced_code(lines: &[String], language: &str) -> String {
    let code = lines.join("\n");
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(3.max(longest + 1));
    format!("{fence}{language}\n{code}\n{fence}")
}

fn wechat_pre(handlers: &dyn Handlers, element: htmd::Element) -> Option<HandlerResult> {
    if !has_class(&element, "code-snippet__js") {
        return handlers.fallback(element);
    }
    let mut lines = Vec::new();
    for child in element.node.children.borrow().iter() {
        match &child.data {
            NodeData::Element { name, .. } if name.local.as_ref() == "code" => {
                let mut line = String::new();
                code_text(child, &mut line);
                // A trailing <br> terminates this line (including an empty line).
                if line.ends_with('\n') {
                    line.pop();
                }
                lines.push(line);
            }
            NodeData::Text { contents } if contents.borrow().trim().is_empty() => {}
            NodeData::Comment { .. } => {}
            _ => return handlers.fallback(element),
        }
    }
    if lines.is_empty() {
        return handlers.fallback(element);
    }
    let language = element
        .attrs
        .iter()
        .find(|a| a.name.local.as_ref() == "data-lang")
        .map(|a| a.value.as_ref())
        .filter(|s| {
            s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+#-_".contains(&b))
        })
        .unwrap_or("");
    Some(format!("\n\n{}\n\n", fenced_code(&lines, language)).into())
}

// Older captures emitted N empty bullets and N one-line fences joined end to end.
// Only repair that matching pair and leave the stored, editable Markdown intact.
fn legacy_snippet(lines: &[&str]) -> Option<(usize, String)> {
    let count = lines
        .iter()
        .take_while(|line| line.trim_end() == "*")
        .count();
    if count == 0
        || !lines.get(count)?.trim().is_empty()
        || lines.get(count + 1)?.trim_end() != "```"
    {
        return None;
    }
    let mut index = count + 2;
    let mut code = Vec::new();
    for n in 0..count {
        let start = index;
        while !matches!(lines.get(index)?.trim_end(), "```" | "``````") {
            index += 1;
        }
        let delimiter = if n + 1 == count { "```" } else { "``````" };
        if lines[index].trim_end() != delimiter {
            return None;
        }
        let fragment = lines[start..index].concat();
        let content = fragment.strip_suffix("\r\n").or_else(|| fragment.strip_suffix('\n')).unwrap_or(&fragment);
        code.push(content.replace('\u{a0}', " "));
        index += 1;
    }
    let mut block = fenced_code(&code, "");
    if lines[index - 1].ends_with('\n') {
        block.push('\n');
    }
    Some((index, block))
}

pub fn reading_markdown<'a>(body: &'a str, url: &str) -> std::borrow::Cow<'a, str> {
    if !body.contains("```")
        || !url::Url::parse(url).is_ok_and(|u| u.host_str() == Some("mp.weixin.qq.com"))
        || !body.lines().any(|line| line.trim_end() == "*")
    {
        return body.into();
    }
    let lines: Vec<_> = body.split_inclusive('\n').collect();
    let mut output = String::new();
    let mut fence = None;
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if fence.is_none()
            && line.trim_end() == "*"
            && (index == 0 || lines[index - 1].trim_end() != "*")
        {
            if let Some((consumed, block)) = legacy_snippet(&lines[index..]) {
                output.push_str(&block);
                index += consumed;
                continue;
            }
        }
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() <= 3 {
            if let Some(marker @ (b'`' | b'~')) = trimmed.bytes().next() {
                let len = trimmed.bytes().take_while(|&b| b == marker).count();
                if let Some((opening, width)) = fence {
                    if marker == opening && len >= width && trimmed[len..].trim().is_empty() {
                        fence = None;
                    }
                } else if len >= 3 && !(marker == b'`' && trimmed[len..].contains('`')) {
                    fence = Some((marker, len));
                }
            }
        }
        output.push_str(line);
        index += 1;
    }
    output.into()
}

fn fingerprint(input: &str) -> (String, Vec<String>, Vec<String>, Vec<&'static str>) {
    let mut text = String::new();
    let mut links = Vec::new();
    let mut blocks = Vec::new();
    let mut tables = Vec::new();
    let mut code: Option<String> = None;
    for event in Parser::new_ext(input, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => info.to_string(),
                    pulldown_cmark::CodeBlockKind::Indented => String::new(),
                };
                code = Some(format!("{language}\0"));
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(value) = code.take() {
                    blocks.push(value);
                }
            }
            Event::Start(Tag::Image { dest_url, .. })
            | Event::Start(Tag::Link { dest_url, .. }) => links.push(dest_url.to_string()),
            Event::Text(value) | Event::Code(value) => {
                if let Some(ref mut block) = code {
                    block.push_str(&value);
                }
                text.extend(value.chars().filter(|ch| !ch.is_whitespace()));
            }
            Event::Start(Tag::Table(_)) => tables.push("table"),
            Event::Start(Tag::TableHead) => tables.push("head"),
            Event::Start(Tag::TableRow) => tables.push("row"),
            Event::Start(Tag::TableCell) => tables.push("cell"),
            Event::End(TagEnd::Table) => tables.push("/table"),
            Event::End(TagEnd::TableHead) => tables.push("/head"),
            Event::End(TagEnd::TableRow) => tables.push("/row"),
            Event::End(TagEnd::TableCell) => tables.push("/cell"),
            _ => {}
        }
    }
    (text, links, blocks, tables)
}

pub fn preserves_content(original: &str, candidate: &str) -> bool {
    !candidate.trim().is_empty()
        && candidate.len() <= 2 * 1024 * 1024
        && fingerprint(original) == fingerprint(candidate)
}

pub fn from_html(input: &str) -> Result<String, String> {
    htmd::HtmlToMarkdown::builder()
        .skip_tags(vec![
            "script", "style", "noscript", "svg", "template", "audio", "video", "iframe", "object",
            "embed",
        ])
        .add_handler(vec!["pre"], wechat_pre)
        .add_handler(vec!["ul", "ol"], |handlers: &dyn Handlers, element: htmd::Element| {
            if has_class(&element, "code-snippet__line-index") { None } else { handlers.fallback(element) }
        })
        .add_handler(
            vec!["img"],
            |_handlers: &dyn htmd::element_handler::Handlers, element: htmd::Element| {
                let attr = |name: &str| {
                    element
                        .attrs
                        .iter()
                        .find(|value| value.name.local.as_ref() == name)
                        .map(|value| value.value.to_string())
                        .filter(|value| !value.trim().is_empty())
                };
                let source = attr("data-original")
                    .or_else(|| attr("data-src"))
                    .or_else(|| attr("data-echo"))
                    .or_else(|| attr("data-lazy-src"))
                    .or_else(|| attr("data-actualsrc"))
                    .or_else(|| attr("_src"))
                    .or_else(|| attr("src"))
                    .or_else(|| {
                        attr("srcset").and_then(|set| {
                            set.split(',')
                                .next()?
                                .split_whitespace()
                                .next()
                                .map(str::to_string)
                        })
                    })?;
                let source = source
                    .trim()
                    .replace('<', "%3C")
                    .replace('>', "%3E")
                    .replace('\\', "%5C")
                    .replace(['\n', '\r'], "");
                let alt = attr("alt")
                    .unwrap_or_default()
                    .replace('\\', "\\\\")
                    .replace('[', "\\[")
                    .replace(']', "\\]")
                    .replace(['\n', '\r'], " ");
                Some(format!("![{alt}](<{source}>)").into())
            },
        )
        .build()
        .convert(input)
        .map_err(|_| "无法转换网页正文".to_string())
}

pub fn render(input: &str, images: &[crate::assets::LocalImage]) -> Result<String, String> {
    if images.len() > 24 {
        return Err("图片数量超过限制".into());
    }
    let mut assets = std::collections::HashMap::new();
    let mut total = 0;
    for image in images {
        total += crate::assets::validate(image)?.len();
        if total > 8 * 1024 * 1024 {
            return Err("图片总大小超过限制".into());
        }
        assets.insert(
            image.source.as_str(),
            format!("data:{};base64,{}", image.mime, image.data),
        );
    }
    render_with_urls(input, assets)
}

pub fn render_refs(input: &str, images: &[crate::image_store::ImageRef]) -> Result<String, String> {
    if images.len() > 24 {
        return Err("图片数量超过限制".into());
    }
    let mut urls = std::collections::HashMap::new();
    for image in images {
        if !crate::image_store::valid_hash(&image.hash) {
            return Err("图片索引无效".into());
        }
        urls.insert(image.source.as_str(), format!("pagehub-image:{}", image.hash));
    }
    render_with_urls(input, urls)
}

fn render_with_urls(input: &str, assets: std::collections::HashMap<&str,String>) -> Result<String,String> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut missing_image = false;
    let mut unsafe_link = false;
    let events = Parser::new_ext(input, options).filter_map(|event| match event {
        Event::Html(_) | Event::InlineHtml(_) => None,
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            if let Some(data_url) = assets.get(dest_url.as_ref()) {
                Some(Event::Start(Tag::Image {
                    link_type,
                    dest_url: CowStr::Boxed(data_url.clone().into_boxed_str()),
                    title,
                    id,
                }))
            } else {
                missing_image = true;
                None
            }
        }
        Event::End(TagEnd::Image) if missing_image => {
            missing_image = false;
            None
        }
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            if url::Url::parse(&dest_url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
            {
                Some(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }))
            } else {
                unsafe_link = true;
                None
            }
        }
        Event::End(TagEnd::Link) if unsafe_link => {
            unsafe_link = false;
            None
        }
        other => Some(other),
    });
    let mut output = String::new();
    html::push_html(&mut output, events);
    Ok(ammonia::Builder::default()
        .add_url_schemes(&["data", "pagehub-image"])
        .clean(&output)
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wechat_line_nodes_render_as_one_code_block_without_line_numbers() {
        let input = r#"<div id="js_content"><ul><li>Node</li><li>Label</li></ul>
        <section class="code-snippet__fix code-snippet__js"><ul class="code-snippet__line-index code-snippet__js"><li></li><li></li><li></li></ul>
        <pre class="code-snippet__js" data-lang="sql"><code><span>CREATE</span>&nbsp;(n)</code><code><br></code><code>&nbsp;&nbsp;<span>RETURN</span> n &lt; 2</code></pre></section><p>之后的正文</p></div>"#;
        let body = from_html(input).unwrap();
        let html = render(&body, &[]).unwrap();
        assert_eq!(html.matches("<pre>").count(), 1, "{body}");
        assert_eq!(html.matches("<li>").count(), 2, "{body}");
        assert!(html.contains("CREATE (n)\n\n  RETURN n &lt; 2\n</code>"), "{html}");
        assert!(body.contains("```sql"));
        assert!(html.contains("<p>之后的正文</p>"));
    }

    #[test]
    fn saved_wechat_snippets_repair_only_matching_numbered_blocks() {
        let url = "https://mp.weixin.qq.com/s/example";
        let old = "*\n*   \n\n```\n| A  | B |\n``````\n| 1  | 2 |\n```\n";
        let expected = "```\n| A  | B |\n| 1  | 2 |\n```\n";
        let body = format!("* normal\n\n{old}\n正文\n\n{old}");
        assert_eq!(reading_markdown(&body, url), format!("* normal\n\n{expected}\n正文\n\n{expected}"));
        assert_eq!(reading_markdown(old, "https://example.org/"), old);
        let quoted = format!("~~~~markdown\n{old}~~~~\n");
        assert_eq!(reading_markdown(&quoted, url), quoted);
        let mismatched = format!("*\n{old}");
        assert_eq!(reading_markdown(&mismatched,url), mismatched);
        let wrapped = old.replace("2 |\n```", "2 |\n  continuation\n```");
        assert_eq!(reading_markdown(&wrapped, url), expected.replace("2 |\n```", "2 |\n  continuation\n```"));
    }

    #[test]
    fn html_conversion_keeps_code_and_tables_but_skips_media() {
        let html = "<article><h2>说明</h2><pre><code>let x = 1;\nlet y = 2;</code></pre><table><tr><th>名称</th><th>数值</th></tr><tr><td>A</td><td>1</td></tr></table><video src='x'></video><audio src='y'></audio><script>bad()</script></article>";
        let result = from_html(html).unwrap();
        assert!(result.contains("let x = 1;"));
        assert!(result.contains("let y = 2;"));
        assert!(result.contains("名称"));
        assert!(result.contains("数值"));
        assert!(result.contains('|'), "表格应转换为 Markdown 表格：{result}");
        assert!(!result.contains("bad()"));
        assert!(!result.contains("<video"));
        assert!(!result.contains("<audio"));
    }

    #[test]
    fn html_conversion_keeps_lazy_loaded_image_sources() {
        let result = from_html(
            "<p>正文<img alt='图片' src='placeholder.gif' data-src='/real/image.png'></p>",
        )
        .unwrap();
        assert!(result.contains("/real/image.png"));
        assert!(!result.contains("placeholder.gif"));
    }

    #[test]
    fn html_conversion_keeps_images_inside_picture() {
        let html = "<div class='opus-module-content'><p>前文</p><div class='opus-para-pic'><picture><source srcset='x.webp'><img src='https://example.com/p.jpg'></picture></div><p>后文</p></div>";
        let result = from_html(html).unwrap();
        assert!(result.contains("https://example.com/p.jpg"), "{result}");
    }

    #[test]
    fn supports_additional_lazy_image_attributes() {
        for attr in ["data-echo", "data-lazy-src", "data-actualsrc", "_src"] {
            let html = format!("<img src='placeholder.gif' {attr}='/real/image.png'>");
            let result = from_html(&html).unwrap();
            assert!(result.contains("/real/image.png"), "{attr}: {result}");
            assert!(!result.contains("placeholder.gif"));
        }
    }

    #[test]
    fn renders_markdown_safely_and_supports_tables_and_code() {
        let result = render("# 标题\n\n| 项 | 值 |\n| --- | --- |\n| a | b |\n\n```rust\nlet x = 1;\n```\n\n<script>alert(1)</script>\n\n[bad](javascript:alert)", &[]).unwrap();
        assert!(result.contains("<h1>"));
        assert!(result.contains("<table>"));
        assert!(result.contains("<code>"));
        assert!(!result.contains("<script"));
        assert!(!result.contains("javascript:"));
    }

    #[test]
    fn renders_only_validated_local_images_and_blocks_data_links() {
        let image = crate::assets::LocalImage {
            source: "https://example.com/p.png".into(),
            mime: "image/png".into(),
            data: "iVBORw0KGgo=".into(),
        };
        let result = render("![图片](https://example.com/p.png)\n\n![缺失](https://example.com/missing.png)\n\n[危险](data:text/html,hello)", &[image]).unwrap();
        assert!(result.contains("src=\"data:image/png;base64,iVBORw0KGgo=\""));
        assert!(!result.contains("https://example.com/missing.png"));
        assert!(!result.contains("href=\"data:"));
        assert!(result.contains("缺失"));
    }

    #[test]
    fn ai_formatting_must_preserve_text_links_images_and_code() {
        let original = "标题\n\n正文\n\n```js\nlet x = 1;\n```\n\n![图](img.png)";
        assert!(preserves_content(
            original,
            "# 标题\n\n正文\n\n```js\nlet x = 1;\n```\n\n![图](img.png)"
        ));
        assert!(!preserves_content(
            original,
            "# 标题\n\n```js\nlet x = 1;\n```\n\n![图](img.png)"
        ));
        let table = "| 名称 | 数量 |\n| --- | --- |\n| A | 1 |";
        assert!(!preserves_content(table, "名称 数量 A 1"));
        assert!(!preserves_content(
            original,
            "# 标题\n\n正文\n\n```js\nlet x=1;\n```\n\n![图](img.png)"
        ));
        assert!(!preserves_content(
            original,
            "# 标题\n\n正文\n\n```js\nlet x = 1;\n```\n\n![图](evil.png)"
        ));
    }
}
