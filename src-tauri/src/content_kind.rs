use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Article,
    Website,
    Repo,
    GithubRepo,
    Profile,
    Video,
    Note,
}

impl ContentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Website => "website",
            Self::Repo => "repo",
            Self::GithubRepo => "github_repo",
            Self::Profile => "profile",
            Self::Video => "video",
            Self::Note => "note",
        }
    }
    pub fn from_stored(value: &str, url: &str) -> Self {
        match value {
            "article" => Self::Article,
            "website" => Self::Website,
            "repo" if matches!(github_target(url), Some(GithubTarget::Repository(..))) => {
                Self::GithubRepo
            }
            "repo" => Self::Repo,
            "github_repo" => Self::GithubRepo,
            "profile" => Self::Profile,
            "video" => Self::Video,
            "note" => Self::Note,
            _ => detect(url),
        }
    }

    pub fn is_link_only(self) -> bool {
        !matches!(self, Self::Article | Self::Note | Self::GithubRepo)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum GithubTarget {
    User(String),
    Repository(String, String),
}

pub fn github_target(raw_url: &str) -> Option<GithubTarget> {
    let url = Url::parse(raw_url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("github.com" | "www.github.com"))
    {
        return None;
    }
    let parts: Vec<_> = url
        .path_segments()?
        .filter(|part| !part.is_empty())
        .collect();
    let owner = *parts.first()?;
    if !owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        || [
            "settings",
            "login",
            "signup",
            "orgs",
            "users",
            "explore",
            "topics",
            "marketplace",
            "search",
            "features",
            "sponsors",
            "notifications",
            "pulls",
            "issues",
            "new",
            "apps",
            "about",
            "collections",
            "events",
            "codespaces",
            "site",
            "enterprise",
        ]
        .iter()
        .any(|name| owner.eq_ignore_ascii_case(name))
    {
        return None;
    }
    match parts.as_slice() {
        [_] => Some(GithubTarget::User(owner.to_string())),
        [_, repo, ..]
            if repo
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                && !repo.is_empty()
                && *repo != "."
                && *repo != ".." =>
        {
            let repo = repo.strip_suffix(".git").unwrap_or(repo);
            if repo.is_empty() {
                None
            } else {
                Some(GithubTarget::Repository(
                    owner.to_string(),
                    repo.to_string(),
                ))
            }
        }
        _ => None,
    }
}

fn host_matches(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

pub fn x_status_id(url: &Url) -> Option<&str> {
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("x.com" | "www.x.com" | "mobile.x.com" | "twitter.com" | "www.twitter.com" | "mobile.twitter.com"))
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    let username = parts.next()?;
    let section = parts.next()?;
    let id = parts.next()?;
    (!username.is_empty() && section.eq_ignore_ascii_case("status") && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

pub fn bilibili_page_kind(url: &Url) -> Option<ContentKind> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.host_str().is_some_and(|host| host_matches(host, "bilibili.com"))
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    let section = parts.next()?;
    if parts.next()?.is_empty() {
        return None;
    }
    match section {
        "opus" => Some(ContentKind::Article),
        "video" => Some(ContentKind::Video),
        _ => None,
    }
}

pub fn detect(raw_url: &str) -> ContentKind {
    let Ok(url) = Url::parse(raw_url.trim()) else {
        return ContentKind::Article;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return ContentKind::Article;
    }
    let Some(host) = url.host_str() else {
        return ContentKind::Article;
    };
    if let Some(kind) = bilibili_page_kind(&url) {
        return kind;
    }
    if matches!(github_target(raw_url), Some(GithubTarget::User(_))) {
        return ContentKind::Profile;
    }
    if matches!(github_target(raw_url), Some(GithubTarget::Repository(..))) {
        return ContentKind::GithubRepo;
    }
    if [
        "github.com",
        "gitlab.com",
        "gitee.com",
        "bitbucket.org",
        "codeberg.org",
    ]
    .iter()
    .any(|domain| host_matches(host, domain))
    {
        ContentKind::Repo
    } else if [
        "youtube.com",
        "youtube-nocookie.com",
        "youtu.be",
        "bilibili.com",
        "b23.tv",
        "vimeo.com",
        "douyin.com",
    ]
    .iter()
    .any(|domain| host_matches(host, domain))
    {
        ContentKind::Video
    } else {
        ContentKind::Article
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_bilibili_opus_and_video_paths() {
        for raw in [
            "https://www.bilibili.com/opus/123?from=feed",
            "https://m.bilibili.com/opus/456/#top",
        ] {
            let url = Url::parse(raw).unwrap();
            assert_eq!(bilibili_page_kind(&url), Some(ContentKind::Article));
            assert_eq!(detect(raw), ContentKind::Article);
        }
        for raw in [
            "https://www.bilibili.com/video/BV1?p=2",
            "https://m.bilibili.com/video/av123/",
        ] {
            let url = Url::parse(raw).unwrap();
            assert_eq!(bilibili_page_kind(&url), Some(ContentKind::Video));
            assert_eq!(detect(raw), ContentKind::Video);
        }
        for raw in [
            "https://www.bilibili.com/opus/",
            "https://www.bilibili.com/opus-other/123",
            "https://bilibili.com.example.org/opus/123",
        ] {
            assert_eq!(bilibili_page_kind(&Url::parse(raw).unwrap()), None);
        }
    }

    #[test]
    fn recognizes_repositories_videos_and_regular_articles() {
        for url in [
            "https://gitlab.com/group/repo",
            "https://gitee.com/a/b",
            "https://codeberg.org/a/b",
        ] {
            assert_eq!(detect(url), ContentKind::Repo, "{url}");
        }
        assert_eq!(detect("https://github.com/yqjc2003"), ContentKind::Profile);
        assert_eq!(
            detect("https://github.com/yqjc2003/fhzy-life"),
            ContentKind::GithubRepo
        );
        assert_eq!(
            ContentKind::from_stored("repo", "https://github.com/a/b"),
            ContentKind::GithubRepo
        );
        assert_eq!(
            github_target("https://github.com/yqjc2003/fhzy-life"),
            Some(GithubTarget::Repository(
                "yqjc2003".into(),
                "fhzy-life".into()
            ))
        );
        assert_eq!(github_target("https://github.com/settings/profile"), None);
        assert_eq!(
            github_target("https://github.com.evil.test/owner/repo"),
            None
        );
        for url in [
            "https://www.youtube.com/watch?v=123",
            "https://youtu.be/123",
            "https://m.bilibili.com/video/BV1",
            "https://b23.tv/abc",
            "https://vimeo.com/123",
        ] {
            assert_eq!(detect(url), ContentKind::Video, "{url}");
        }
        for url in [
            "https://juejin.cn/post/123",
            "https://github.com.example.org/a/b",
            "https://example.com/?url=youtube.com",
            "https://example.github.io/article",
            "file://github.com/a/b",
        ] {
            assert_eq!(detect(url), ContentKind::Article, "{url}");
        }
    }
}
