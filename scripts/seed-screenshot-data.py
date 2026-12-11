"""Seed an isolated PageHub data directory with sample items for store screenshots."""
import json
import os
import sqlite3

db = os.path.join(os.environ["TEMP"], "pagehub-shot-data", "pagehub.sqlite3")
c = sqlite3.connect(db)

long_article = """# 把打开的标签页，收成自己的书架

窗框的影子越过了书脊。我把那句话读了两遍，在页边留下一道浅浅的线——第二次读到这里，才注意到时间是靠光影写出来的。

## 收藏不是囤积

标签页越开越多的时候，真正缺的并不是存储空间，而是一个愿意回去看第二遍的理由。收进来的东西会慢慢变旧，只有被重新翻开的那几篇，才会真的留在记忆里。

- 先收，再读，最后删掉不再需要的
- 用标签说明"为什么留下它"，而不只是"它讲了什么"
- 读到一半离开时，位置记得住

## 离线的那一部分

正文和配图都在本地，网络断了也能接着读。字体、字号、底色可以按自己的习惯调，批注写在原文旁边，回到笔记里还能找到它对应的那一段。

> 留白的部分，才是这本书真正要讲的内容。

读完之后把一句话写进笔记，比收藏一百篇没有打开过的文章更有用。
"""

items = [
    ("https://sspai.com/post/88888", "把打开的标签页，收成自己的书架", "一篇关于阅读与收纳的长文",
     ["阅读", "工具"], long_article, 1, 0, "article"),
    ("https://github.com/rust-lang/rust", "rust-lang/rust",
     "Empowering everyone to build reliable and efficient software.", ["Rust", "开源"],
     "# rust-lang/rust\n\nA language empowering everyone to build reliable and efficient software.", 0, 0, "repo"),
    ("https://www.bilibili.com/video/BV1xx411c7mD", "一次只做一件事：本地优先的资料库设计", "关于 local-first 架构的对谈",
     ["架构", "视频"], "# 一次只做一件事\n\n视频简介：聊聊数据放在自己电脑上的取舍。", 0, 0, "video"),
    ("https://mp.weixin.qq.com/s/abcdefg", "写作是思考的副产品", "写在读完一本笔记之后",
     ["写作", "随笔"], "# 写作是思考的副产品\n\n写作不是整理想法的终点，而是让想法浮现的方式。", 1, 0, "article"),
    ("https://www.example.com/notes-on-calm", "读《宁静的力量》", "读书笔记", ["读书笔记"],
     "# 读《宁静的力量》\n\n留白的部分，才是这本书真正要讲的内容。", 0, 0, "note"),
]
c.execute("DELETE FROM items")
for url, title, summary, tags, body, liked, archived, kind in items:
    c.execute(
        "INSERT INTO items (url,title,summary,tags,body,source_note,liked,archived,content_type,created_at) "
        "VALUES (?,?,?,?,?,'',?,?,?,datetime('now'))",
        (url, title, summary, json.dumps(tags, ensure_ascii=False), body, liked, archived, kind),
    )
for name in ("阅读", "工具", "Rust", "开源", "架构", "视频", "写作", "随笔", "读书笔记"):
    c.execute("INSERT OR REPLACE INTO custom_tags (name) VALUES (?)", (name,))
c.commit()
print("items:", c.execute("select count(*) from items").fetchone()[0])
