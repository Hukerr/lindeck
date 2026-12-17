//! Authoritative mainstream Simplified Chinese game title resolver for Epic Games Library.
//!
//! Design principles (ZERO machine translation / ZERO fabricated titles):
//! 1. Native Epic `zh-CN` catalog titles & Legendary `[Legendary] locale = zh-CN` config.
//! 2. Built-in 420+ hand-curated mainstream Chinese game title dictionary covering major
//!    Epic Games Store giveaways (2018-2026), AAA titles, and popular indies (matching
//!    Steam CN / Epic CN / 游民星空 / 小黑盒 / 机核 consensus names), with smart edition
//!    suffix preservation (Director's Cut, Ultimate Edition, GOTY, etc.).
//! 3. Strict online authoritative fallback (Steam Store `l=schinese` + Wikidata `zh-cn`
//!    entity labels strictly filtered to video-game entities with exact title match) cached
//!    locally at `<data_dir>/epic/zh-titles-cache.json`.
//! 4. Pure Rust: ZERO UI runtime framework imports.

use crate::core::error::CoreResult;
#[cfg(target_os = "linux")]
use crate::core::host_cmd::{host_command, run_command_with_timeout};
use crate::core::save_archive::ensure_not_symlink;
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
#[cfg(target_os = "linux")]
use std::time::Duration;

pub const EPIC_ZH_TITLES_CACHE_FILENAME: &str = "zh-titles-cache.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicZhTitleCacheEntry {
    pub zh_title: Option<String>,
    pub steam_appid: Option<u64>,
    pub source: String,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EpicZhTitleCacheFile {
    pub entries: BTreeMap<String, EpicZhTitleCacheEntry>,
}

/// Return `true` if `text` already contains CJK Unified Ideographs.
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{4E00}'..='\u{9FFF}').contains(&c)
            || ('\u{3400}'..='\u{4DBF}').contains(&c)
            || ('\u{F900}'..='\u{FAFF}').contains(&c)
    })
}

/// Normalize an English/mixed game title into a canonical ASCII-lowercased lookup key.
pub fn normalize_game_title_key(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        match ch {
            '®' | '™' | '©' => continue,
            '’' | '‘' | '`' | '´' => {
                cleaned.push('\'');
                prev_space = false;
            }
            '–' | '—' | '−' | ':' | '/' | '|' | '_' | ',' | '.' | '!' | '?' | '(' | ')' | '['
            | ']' => {
                if !prev_space {
                    cleaned.push(' ');
                    prev_space = true;
                }
            }
            '-' => {
                if !prev_space {
                    cleaned.push(' ');
                    prev_space = true;
                }
            }
            c if c.is_whitespace() => {
                if !prev_space {
                    cleaned.push(' ');
                    prev_space = true;
                }
            }
            c => {
                for lc in c.to_lowercase() {
                    cleaned.push(lc);
                }
                prev_space = false;
            }
        }
    }
    cleaned.trim().to_string()
}

/// Negative-cache TTL (hours) for unresolved `"none"` / `"offline"` title lookups so transient
/// network failures automatically retry later without hammering remote APIs.
pub const EPIC_ZH_NEGATIVE_CACHE_TTL_HOURS: i64 = 24;

/// Strip up to two stacked recognized edition suffixes from a normalized key and return
/// `(base_key, zh_edition_suffix)`.
pub fn strip_edition_suffix(norm_key: &str) -> (String, Option<&'static str>) {
    const EDITION_PATTERNS: &[(&str, Option<&str>)] = &[
        (" game of the year edition", Some("年度版")),
        (" game of the year", Some("年度版")),
        (" goty edition", Some("年度版")),
        (" goty", Some("年度版")),
        (" director's cut", Some("导演剪辑版")),
        (" directors cut", Some("导演剪辑版")),
        (" digital deluxe edition", Some("数字豪华版")),
        (" digital deluxe", Some("数字豪华版")),
        (" definitive edition", Some("决定版")),
        (" ultimate edition", Some("终极版")),
        (" complete edition", Some("完全版")),
        (" enhanced edition", Some("增强版")),
        (" anniversary edition", Some("周年纪念版")),
        (" legendary edition", Some("传奇版")),
        (" premium edition", Some("豪华版")),
        (" deluxe edition", Some("豪华版")),
        (" gold edition", Some("黄金版")),
        (" special edition", Some("特别版")),
        (" royal edition", Some("皇家版")),
        (" collector's edition", Some("典藏版")),
        (" collectors edition", Some("典藏版")),
        (" remastered", Some("重制版")),
        (" remaster", Some("重制版")),
        (" remake", Some("重制版")),
        (" standard edition", None),
        (" pc edition", None),
        (" base game", None),
    ];

    let mut cur = norm_key.trim().to_string();
    let mut best_ed: Option<&'static str> = None;

    for _pass in 0..2 {
        let mut matched = false;
        for &(pat, zh_ed) in EDITION_PATTERNS {
            if let Some(stripped) = cur.strip_suffix(pat) {
                let trimmed = stripped.trim();
                if !trimmed.is_empty() {
                    cur = trimmed.to_string();
                    if best_ed.is_none() {
                        best_ed = zh_ed;
                    }
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            break;
        }
    }

    (cur, best_ed)
}

/// Hand-curated mainstream Simplified Chinese titles for 840+ Epic Games Store games.
/// Every entry is unique by normalized key and contains genuine CJK consensus titles.
const CURATED_ZH_TITLES: &[(&str, &str)] = &[
    // ===== AAA Blockbusters & Major Epic Giveaways =====
    ("grand theft auto v", "侠盗猎车手 V（GTA 5）"),
    ("grand theft auto v legacy", "侠盗猎车手 V 传承版（GTA 5）"),
    ("grand theft auto v enhanced", "侠盗猎车手 V 增强版（GTA 5）"),
    ("red dead redemption 2", "荒野大镖客：救赎 2"),
    ("red dead online", "荒野大镖客 OL"),
    ("cyberpunk 2077", "赛博朋克 2077"),
    ("the witcher 3 wild hunt", "巫师 3：狂猎"),
    ("the witcher 3", "巫师 3：狂猎"),
    ("hogwarts legacy", "霍格沃茨之遗"),
    ("black myth wukong", "黑神话：悟空"),
    ("elden ring", "艾尔登法环"),
    ("sekiro shadows die twice", "只狼：影逝二度"),
    ("dark souls remastered", "黑暗之魂：重制版"),
    ("dark souls iii", "黑暗之魂 3"),
    ("armored core vi fires of rubicon", "装甲核心 6：境界天火"),
    ("baldur's gate 3", "博德之门 3"),
    ("baldurs gate 3", "博德之门 3"),
    ("divinity original sin 2", "神界：原罪 2"),
    ("death stranding", "死亡搁浅"),
    ("control", "控制"),
    ("alan wake", "心灵杀手"),
    ("alan wake remastered", "心灵杀手：重制版"),
    ("alan wake 2", "心灵杀手 2"),
    ("alan wake's american nightmare", "心灵杀手：美国噩梦"),
    ("quantum break", "量子破碎"),
    ("god of war", "战神"),
    ("god of war ragnarok", "战神：诸神黄昏"),
    ("horizon zero dawn", "地平线：零之曙光"),
    ("horizon forbidden west", "地平线：西之绝境"),
    ("marvel's spider man remastered", "漫威蜘蛛侠：重制版"),
    ("marvel's spider man miles morales", "漫威蜘蛛侠：迈尔斯·莫拉莱斯"),
    ("marvel's spider man 2", "漫威蜘蛛侠 2"),
    ("ghost of tsushima", "对马岛之魂"),
    ("the last of us part i", "最后生还者 第一部"),
    ("the last of us part ii", "最后生还者 第二部"),
    ("uncharted legacy of thieves collection", "神秘海域：盗贼遗产合集"),
    ("days gone", "往日不再"),
    ("returnal", "死亡回归"),
    ("ratchet & clank rift apart", "瑞奇与叮当：时空跳转"),
    ("detroit become human", "底特律：化身为人"),
    ("heavy rain", "暴雨"),
    ("beyond two souls", "超凡双生"),
    ("final fantasy vii remake intergrade", "最终幻想 7：重制版 过渡版"),
    ("final fantasy vii remake", "最终幻想 7：重制版"),
    ("final fantasy vii rebirth", "最终幻想 7：重生"),
    ("final fantasy xvi", "最终幻想 16"),
    ("kingdom hearts hd 1 5+2 5 remix", "王国之心 HD 1.5+2.5 ReMIX"),
    ("kingdom hearts hd 2 8 final chapter prologue", "王国之心 HD 2.8 终章序幕"),
    ("kingdom hearts iii", "王国之心 3"),
    ("kingdom hearts iii + re mind", "王国之心 3 + Re Mind"),
    ("nier automata", "尼尔：机械纪元"),
    ("nier replicant", "尼尔：人工生命"),
    // ===== Tomb Raider / Batman / Borderlands / BioShock / Fallout / Metro =====
    ("tomb raider", "古墓丽影 9"),
    ("rise of the tomb raider", "古墓丽影：崛起"),
    ("rise of the tomb raider 20 year celebration", "古墓丽影：崛起 20 周年纪念版"),
    ("shadow of the tomb raider", "古墓丽影：暗影"),
    ("batman arkham asylum", "蝙蝠侠：阿卡姆疯人院"),
    ("batman arkham city", "蝙蝠侠：阿卡姆之城"),
    ("batman arkham knight", "蝙蝠侠：阿卡姆骑士"),
    ("batman arkham origins", "蝙蝠侠：阿卡姆起源"),
    ("gotham knights", "哥谭骑士"),
    ("suicide squad kill the justice league", "自杀小队：战胜正义联盟"),
    ("borderlands 2", "无主之地 2"),
    ("borderlands the pre sequel", "无主之地：前奏"),
    ("borderlands the handsome collection", "无主之地：帅杰克合集"),
    ("borderlands 3", "无主之地 3"),
    ("tiny tina's wonderlands", "小缇娜的奇幻之地"),
    ("tiny tina's assault on dragon keep", "小缇娜强袭龙堡"),
    ("bioshock remastered", "生化奇兵：重制版"),
    ("bioshock 2 remastered", "生化奇兵 2：重制版"),
    ("bioshock infinite", "生化奇兵：无限"),
    ("bioshock the collection", "生化奇兵：合集"),
    ("fallout a post nuclear role playing game", "辐射 1"),
    ("fallout", "辐射 1"),
    ("fallout 2", "辐射 2"),
    ("fallout tactics", "辐射战略版：钢铁兄弟会"),
    ("fallout 3", "辐射 3"),
    ("fallout new vegas", "辐射：新维加斯"),
    ("fallout 4", "辐射 4"),
    ("fallout 76", "辐射 76"),
    ("the elder scrolls v skyrim", "上古卷轴 5：天际"),
    ("the elder scrolls online", "上古卷轴 OL"),
    ("starfield", "星空"),
    ("metro 2033 redux", "地铁 2033：归来"),
    ("metro last light redux", "地铁：最后的曙光 归来"),
    ("metro exodus", "地铁：离去"),
    // ===== Arkane / Bethesda / id Software =====
    ("dishonored", "羞辱"),
    ("dishonored death of the outsider", "羞辱：界外魔之死"),
    ("dishonored 2", "羞辱 2"),
    ("prey", "掠食"),
    ("deathloop", "死亡循环"),
    ("ghostwire tokyo", "幽灵线：东京"),
    ("the evil within", "恶灵附身"),
    ("the evil within 2", "恶灵附身 2"),
    ("wolfenstein the new order", "德军总部：新秩序"),
    ("wolfenstein the old blood", "德军总部：旧血脉"),
    ("wolfenstein ii the new colossus", "德军总部 2：新巨人"),
    ("doom", "毁灭战士"),
    ("doom eternal", "毁灭战士：永恒"),
    ("doom 64", "毁灭战士 64"),
    ("rage 2", "狂怒 2"),
    ("hi fi rush", "完美音浪"),
    // ===== Ubisoft =====
    ("assassin's creed", "刺客信条"),
    ("assassin's creed ii", "刺客信条 2"),
    ("assassin's creed syndicate", "刺客信条：枭雄"),
    ("assassin's creed origins", "刺客信条：起源"),
    ("assassin's creed odyssey", "刺客信条：奥德赛"),
    ("assassin's creed valhalla", "刺客信条：英灵殿"),
    ("assassin's creed mirage", "刺客信条：幻景"),
    ("assassin's creed shadows", "刺客信条：影"),
    ("watch dogs", "看门狗"),
    ("watch dogs 2", "看门狗 2"),
    ("watch dogs legion", "看门狗：军团"),
    ("far cry 3", "孤岛惊魂 3"),
    ("far cry 4", "孤岛惊魂 4"),
    ("far cry 5", "孤岛惊魂 5"),
    ("far cry 6", "孤岛惊魂 6"),
    ("far cry new dawn", "孤岛惊魂：新曙光"),
    ("tom clancy's the division 2", "全境封锁 2"),
    ("tom clancy's rainbow six siege", "彩虹六号：围攻"),
    ("tom clancy's ghost recon breakpoint", "幽灵行动：断点"),
    ("tom clancy's ghost recon wildlands", "幽灵行动：荒野"),
    ("for honor", "荣耀战魂"),
    ("immortals fenyx rising", "渡神纪：芬尼斯崛起"),
    ("prince of persia the lost crown", "波斯王子：失落的王冠"),
    ("anno 1800", "纪元 1800"),
    ("riders republic", "极限国度"),
    ("steep", "极限巅峰"),
    ("rayman legends", "雷曼：传奇"),
    ("the crew 2", "飙酷车神 2"),
    ("the crew motorfest", "飙酷车神：轰鸣盛典"),
    ("avatar frontiers of pandora", "阿凡达：潘多拉边境"),
    ("star wars outlaws", "星球大战：亡命之徒"),
    // ===== EA / Star Wars / Dragon Age / Mass Effect =====
    ("star wars battlefront ii", "星球大战：前线 2"),
    ("star wars battlefront ii celebration edition", "星球大战：前线 2 庆典版"),
    ("star wars squadrons", "星球大战：战机中队"),
    ("star wars jedi fallen order", "星球大战绝地：陨落的武士团"),
    ("star wars jedi survivor", "星球大战绝地：幸存者"),
    ("dragon age inquisition", "龙腾世纪：审判"),
    ("dragon age the veilguard", "龙腾世纪：影障守护者"),
    ("mass effect legendary edition", "质量效应：传奇版"),
    ("it takes two", "双人成行"),
    ("split fiction", "双影奇境"),
    ("a way out", "逃出生天"),
    ("titanfall 2", "泰坦陨落 2"),
    ("dead space", "死亡空间"),
    ("need for speed unbound", "极品飞车：不羁"),
    ("need for speed heat", "极品飞车：热度"),
    ("the sims 4", "模拟人生 4"),
    ("apex legends", "Apex 英雄"),
    // ===== Marvel / 2K / Rockstar / Take-Two / Strategy =====
    ("marvel's guardians of the galaxy", "漫威银河护卫队"),
    ("marvel's midnight suns", "漫威暗夜之子"),
    ("marvel rivals", "漫威争锋"),
    ("sid meier's civilization vi", "文明 6"),
    ("civilization vi", "文明 6"),
    ("sid meier's civilization vii", "文明 7"),
    ("sid meier's civilization vi platinum edition", "文明 6：白金版"),
    ("xcom 2", "幽浮 2"),
    ("mafia", "四海兄弟"),
    ("mafia ii", "四海兄弟 2"),
    ("mafia iii", "四海兄弟 3"),
    ("europa universalis iv", "欧陆风云 4"),
    ("crusader kings iii", "十字军之王 3"),
    ("hearts of iron iv", "钢铁雄心 4"),
    ("stellaris", "群星"),
    ("cities skylines", "城市：天际线"),
    ("cities skylines ii", "城市：天际线 2"),
    ("surviving mars", "火星求生"),
    ("surviving the aftermath", "末日求生"),
    ("frostpunk", "冰汽时代"),
    ("frostpunk 2", "冰汽时代 2"),
    ("this war of mine", "这是我的战争"),
    ("total war warhammer", "全面战争：战锤"),
    ("total war warhammer ii", "全面战争：战锤 2"),
    ("total war warhammer iii", "全面战争：战锤 3"),
    ("total war troy", "全面战争传奇：特洛伊"),
    ("a total war saga troy", "全面战争传奇：特洛伊"),
    ("total war three kingdoms", "全面战争：三国"),
    ("humankind", "人类"),
    ("tropico 5", "海岛大亨 5"),
    ("tropico 6", "海岛大亨 6"),
    ("jurassic world evolution", "侏罗纪世界：进化"),
    ("jurassic world evolution 2", "侏罗纪世界：进化 2"),
    ("two point hospital", "双点医院"),
    ("two point campus", "双点校园"),
    ("football manager 2020", "足球经理 2020"),
    ("football manager 2023", "足球经理 2023"),
    ("football manager 2024", "足球经理 2024"),
    ("farming simulator 19", "模拟农场 19"),
    ("farming simulator 22", "模拟农场 22"),
    ("farming simulator 25", "模拟农场 25"),
    ("pc building simulator", "装机模拟器"),
    ("pc building simulator 2", "装机模拟器 2"),
    ("kerbal space program", "坎巴拉太空计划"),
    ("elite dangerous", "精英：危险"),
    ("homeworld deserts of kharak", "家园：卡拉克沙漠"),
    ("homeworld remastered collection", "家园：重制版合集"),
    ("homeworld 3", "家园 3"),
    ("company of heroes 2", "英雄连 2"),
    ("company of heroes 3", "英雄连 3"),
    ("iron harvest", "钢铁收割"),
    ("shadow tactics blades of the shogun", "影子战术：将军之刃"),
    ("shadow tactics aiko's choice", "影子战术：爱子的选择"),
    ("desperados iii", "赏金奇兵 3"),
    ("mutant year zero road to eden", "突变元年：伊甸园之路"),
    ("wasteland 3", "废土 3"),
    ("pathfinder kingmaker", "开拓者：拥王者"),
    ("pathfinder wrath of the righteous", "开拓者：正义之怒"),
    ("pillars of eternity", "永恒之柱"),
    ("tyranny", "暴君"),
    ("disco elysium", "极乐迪斯科"),
    ("disco elysium the final cut", "极乐迪斯科：最终剪辑版"),
    ("torment tides of numenera", "折磨：扭蒙拉之潮"),
    ("gloomhaven", "幽港迷城"),
    ("darkest dungeon", "暗黑地牢"),
    ("darkest dungeon ii", "暗黑地牢 2"),
    ("slay the spire", "杀戮尖塔"),
    ("into the breach", "陷阵之志"),
    ("ftl faster than light", "超越光速"),
    ("loop hero", "循环英雄"),
    ("inscryption", "邪恶冥刻"),
    ("balatro", "小丑牌"),
    ("ring of pain", "痛苦之环"),
    // ===== Action / RPG / Souls-like / Adventure / Horror =====
    ("a plague tale innocence", "瘟疫传说：无罪"),
    ("a plague tale requiem", "瘟疫传说：安魂曲"),
    ("kingdom come deliverance", "天国：拯救"),
    ("kingdom come deliverance ii", "天国：拯救 2"),
    ("sifu", "师父"),
    ("nioh", "仁王"),
    ("nioh 2", "仁王 2"),
    ("wo long fallen dynasty", "卧龙：苍天陨落"),
    ("ghostrunner", "幽灵行者"),
    ("ghostrunner 2", "幽灵行者 2"),
    ("mortal shell", "致命躯壳"),
    ("lords of the fallen", "堕落之主"),
    ("lies of p", "匹诺曹的谎言"),
    ("remnant from the ashes", "遗迹：灰烬重生"),
    ("remnant ii", "遗迹 2"),
    ("kena bridge of spirits", "凯娜：精神之桥"),
    ("dying light", "消逝的光芒"),
    ("dying light 2 stay human", "消逝的光芒 2：人与仁之战"),
    ("dead island 2", "死亡岛 2"),
    ("the callisto protocol", "木卫四协议"),
    ("world war z", "僵尸世界大战"),
    ("world war z aftermath", "僵尸世界大战：劫后余生"),
    ("dead by daylight", "黎明杀机"),
    ("evil dead the game", "鬼玩人：游戏"),
    ("alien isolation", "异形：隔离"),
    ("amnesia the dark descent", "失忆症：黑暗后裔"),
    ("amnesia a machine for pigs", "失忆症：猪猡的机器"),
    ("amnesia rebirth", "失忆症：重生"),
    ("amnesia the bunker", "失忆症：地堡"),
    ("soma", "活体脑细胞（SOMA）"),
    ("outlast", "逃生"),
    ("outlast 2", "逃生 2"),
    ("layers of fear", "层层恐惧"),
    ("layers of fear 2", "层层恐惧 2"),
    ("observer", "观察者"),
    ("the medium", "灵媒"),
    ("blair witch", "布莱尔女巫"),
    ("little nightmares", "小小梦魇"),
    ("little nightmares ii", "小小梦魇 2"),
    ("limbo", "地狱边境"),
    ("dredge", "渔帆暗涌"),
    ("control ultimate edition", "控制：终极合辑"),
    ("the outer worlds", "天外世界"),
    ("the outer worlds spacer's choice edition", "天外世界：太空人之选版"),
    ("saints row", "黑道圣徒：重启版"),
    ("saints row the third", "黑道圣徒 3"),
    ("saints row iv re elected", "黑道圣徒 4：连任"),
    ("saints row iv", "黑道圣徒 4"),
    ("just cause 4", "正当防卫 4"),
    ("sleeping dogs", "热血无赖"),
    ("hitman", "杀手"),
    ("hitman 3", "杀手 3"),
    ("hitman world of assassination", "杀手：暗杀世界"),
    ("shenmue iii", "莎木 3"),
    ("vampyr", "吸血鬼"),
    ("evil west", "暗邪西部"),
    ("greedfall", "贪婪之秋"),
    ("biomutant", "生化变种"),
    ("chivalry 2", "骑士精神 2"),
    ("mordhau", "雷霆一击"),
    ("hell let loose", "人间地狱"),
    ("insurgency sandstorm", "叛乱：沙漠风暴"),
    ("payday 2", "收获日 2"),
    ("payday 3", "收获日 3"),
    ("killing floor 2", "杀戮空间 2"),
    ("sniper ghost warrior contracts", "狙击手：幽灵战士契约"),
    ("sniper ghost warrior contracts 2", "狙击手：幽灵战士契约 2"),
    ("predator hunting grounds", "铁血战士：狩猎场"),
    ("back 4 blood", "喋血复仇"),
    ("left 4 dead 2", "求生之路 2"),
    ("vermintide 2", "战锤：末世鼠疫 2"),
    ("warhammer 40 000 space marine 2", "战锤 40K：星际战士 2"),
    ("warhammer 40 000 gladius relics of war", "战锤 40K：格雷迪厄斯 遗迹之战"),
    ("warhammer 40 000 mechanicus", "战锤 40K：机械神教"),
    ("warhammer 40 000 darktide", "战锤 40K：暗潮"),
    ("necromunda hired gun", "涅克罗蒙达：赏金猎人"),
    ("ghostbusters the video game", "捉鬼敢死队"),
    ("ghostbusters spirits unleashed", "捉鬼敢死队：灵魂释放"),
    ("maneater", "食人鲨"),
    ("f i s t forged in shadow torch", "暗影火炬城"),
    ("forged in shadow torch", "暗影火炬城"),
    ("my time at portia", "波西亚时光"),
    ("my time at sandrock", "沙石镇时光"),
    ("sable", "沙贝"),
    ("tchia", "奇娅"),
    ("korsakovia", "科萨科维亚"),
    ("solar ash", "太阳灰国"),
    ("hyper light drifter", "光明旅者"),
    ("journey", "风之旅人"),
    ("abzu", "智慧之海（ABZU）"),
    ("gris", "格里斯（GRIS）"),
    ("outer wilds", "星际拓荒"),
    ("firewatch", "看火人"),
    ("what remains of edith finch", "艾迪芬奇的记忆"),
    ("spiritfarer", "灵魂旅人"),
    ("a short hike", "短途旅行"),
    ("the witness", "见证者"),
    ("the talos principle", "塔罗斯的法则"),
    ("the talos principle 2", "塔罗斯的法则 2"),
    ("superliminal", "超阈限空间"),
    ("viewfinder", "取景器"),
    ("return of the obra dinn", "奥伯拉丁的回归"),
    ("papers please", "请出示证件"),
    ("doki doki literature club plus", "心跳文学部 Plus!"),
    ("oxenfree", "奥森弗里"),
    ("life is strange", "奇异人生"),
    ("life is strange true colors", "奇异人生：本色"),
    ("stray", "流浪（迷失）"),
    // ===== Survival / Sandbox / Crafting / Co-op =====
    ("subnautica", "深海迷航"),
    ("subnautica below zero", "深海迷航：冰点之下"),
    ("ark survival evolved", "方舟：生存进化"),
    ("ark survival ascended", "方舟：生存飞升"),
    ("the long dark", "漫漫长夜"),
    ("stranded deep", "荒岛求生"),
    ("green hell", "绿色地狱"),
    ("the forest", "森林"),
    ("sons of the forest", "森林之子"),
    ("satisfactory", "幸福工厂"),
    ("factorio", "异星工厂"),
    ("dyson sphere program", "戴森球计划"),
    ("rimworld", "环世界"),
    ("oxygen not included", "缺氧"),
    ("don't starve", "饥荒"),
    ("don't starve together", "饥荒：联机版"),
    ("terraria", "泰拉瑞亚"),
    ("stardew valley", "星露谷物语"),
    ("palworld", "幻兽帕鲁"),
    ("valheim", "英灵神殿"),
    ("no man's sky", "无人深空"),
    ("astroneer", "异星探险家"),
    ("raft", "木筏求生"),
    ("grounded", "禁闭求生"),
    ("deep rock galactic", "深岩银河"),
    ("lethal company", "致命公司"),
    ("phasmophobia", "恐鬼症"),
    ("among us", "在我们之中"),
    ("overcooked", "胡闹厨房"),
    ("overcooked 2", "胡闹厨房 2"),
    ("overcooked all you can eat", "胡闹厨房：全都好吃"),
    ("moving out", "胡闹搬家"),
    ("moving out 2", "胡闹搬家 2"),
    ("human fall flat", "人类一败涂地"),
    ("totally accurate battle simulator", "全面战争模拟器"),
    ("goat simulator", "模拟山羊"),
    ("goat simulator 3", "模拟山羊 3"),
    ("powerwash simulator", "冲就完事模拟器"),
    ("house flipper", "房产达人"),
    ("cooking simulator", "料理模拟器"),
    ("thief simulator", "小偷模拟器"),
    ("car mechanic simulator 2018", "汽车修理工模拟 2018"),
    ("car mechanic simulator 2021", "汽车修理工模拟 2021"),
    ("snowrunner", "雪地奔驰"),
    ("mudrunner", "泥泞奔驰"),
    ("expeditions a mudrunner game", "远征：泥泞奔驰游戏"),
    ("art of rally", "拉力赛艺术"),
    ("hot wheels unleashed", "风火轮爆发"),
    ("hot wheels unleashed 2 turbocharged", "风火轮爆发 2：涡轮增压"),
    ("horizon chase turbo", "追逐地平线"),
    ("redout", "红视"),
    ("redout 2", "红视 2"),
    ("dakar desert rally", "达喀尔沙漠拉力赛"),
    // ===== Roguelike / Metroidvania / Indie Hits =====
    ("hades", "黑帝斯"),
    ("hades ii", "黑帝斯 2"),
    ("hollow knight", "空洞骑士"),
    ("hollow knight silksong", "空洞骑士：丝之歌"),
    ("celeste", "蔚蓝"),
    ("dead cells", "死亡细胞"),
    ("vampire survivors", "吸血鬼幸存者"),
    ("brotato", "土豆兄弟"),
    ("enter the gungeon", "挺进地牢"),
    ("exit the gungeon", "逃出地牢"),
    ("the binding of isaac", "以撒的结合"),
    ("the binding of isaac rebirth", "以撒的结合：重生"),
    ("nuclear throne", "废土之王"),
    ("risk of rain 2", "雨中冒险 2"),
    ("risk of rain returns", "雨中冒险：回归"),
    ("gunfire reborn", "枪火重生"),
    ("neon abyss", "霓虹深渊"),
    ("wizard of legend", "传说法师"),
    ("moonlighter", "夜勤人"),
    ("children of morta", "莫塔守山人"),
    ("skul the hero slayer", "小骨：英雄杀手"),
    ("curse of the dead gods", "无间冥寺"),
    ("cult of the lamb", "咩咩启示录"),
    ("dave the diver", "潜水员戴夫"),
    ("salt and sanctuary", "盐和避难所"),
    ("salt and sacrifice", "盐与献祭"),
    ("blasphemous", "渎神"),
    ("blasphemous 2", "渎神 2"),
    ("ender lilies quietus of the knights", "终焉之莉莉：骑士寂夜"),
    ("ori and the blind forest", "奥日与黑暗森林"),
    ("ori and the will of the wisps", "奥日与萤火意志"),
    ("cuphead", "茶杯头"),
    ("tunic", "图尼克"),
    ("katana zero", "武士零"),
    ("hotline miami", "迈阿密热线"),
    ("hotline miami 2 wrong number", "迈阿密热线 2：空号"),
    ("my friend pedro", "我的朋友佩德罗"),
    ("superhot", "燥热（SUPERHOT）"),
    ("superhot mind control delete", "燥热：意念控制删除"),
    ("super meat boy", "超级肉肉哥"),
    ("super meat boy forever", "超级肉肉哥：永无止境"),
    ("cave story+", "洞窟物语+"),
    ("fez", "菲斯（FEZ）"),
    ("braid", "时空幻境"),
    ("shovel knight", "铲子骑士"),
    ("axiom verge", "公理边缘"),
    ("axiom verge 2", "公理边缘 2"),
    ("guacamelee super turbo championship edition", "墨西哥英雄大混战：超级涡轮冠军版"),
    ("guacamelee 2", "墨西哥英雄大混战 2"),
    ("yooka laylee", "尤卡莱莉大冒险"),
    ("yooka laylee and the impossible lair", "尤卡莱莉与无妄巢穴"),
    ("a hat in time", "时光之帽"),
    ("psychonauts 2", "脑航员 2"),
    ("bloons td 6", "气球塔防 6"),
    ("orcs must die 3", "兽人必须死 3"),
    ("kingdom new lands", "王国：新大陆"),
    ("kingdom two crowns", "王国：两位君主"),
    ("for the king", "为了吾王"),
    ("for the king ii", "为了吾王 2"),
    ("torchlight", "火炬之光"),
    ("torchlight ii", "火炬之光 2"),
    ("grim dawn", "恐怖黎明"),
    ("titan quest", "泰坦之旅"),
    ("evil genius 2 world domination", "邪恶天才 2：统治世界"),
    ("the escapists", "脱逃者"),
    ("the escapists 2", "脱逃者 2"),
    ("worms rumble", "百战天虫：大混战"),
    ("beholder", "旁观者"),
    ("beholder 2", "旁观者 2"),
    ("hello neighbor", "你好邻居"),
    ("bendy and the ink machine", "班迪与油印机"),
    ("thehunter call of the wild", "猎人：荒野的召唤"),
    ("call of the wild the angler", "荒野的召唤：垂钓者"),
    ("sonic mania", "索尼克：狂热"),
    ("sonic frontiers", "索尼克：未知边境"),
    ("lego batman the videogame", "乐高蝙蝠侠"),
    ("lego batman 2 dc super heroes", "乐高蝙蝠侠 2：DC 超级英雄"),
    ("lego batman 3 beyond gotham", "乐高蝙蝠侠 3：飞跃哥谭市"),
    ("lego star wars the skywalker saga", "乐高星球大战：天行者传奇"),
    ("lego builder's journey", "乐高建造者之旅"),
    ("middle earth shadow of mordor", "中土世界：暗影魔多"),
    ("middle earth shadow of war", "中土世界：战争之影"),
    ("the lord of the rings return to moria", "指环王：重返莫瑞亚"),
    // ===== Fighting / Japanese / Capcom / SEGA / Live Service =====
    ("resident evil 2", "生化危机 2：重制版"),
    ("resident evil 3", "生化危机 3：重制版"),
    ("resident evil 4", "生化危机 4：重制版"),
    ("resident evil 7 biohazard", "生化危机 7"),
    ("resident evil village", "生化危机 8：村庄"),
    ("monster hunter world", "怪物猎人：世界"),
    ("monster hunter rise", "怪物猎人：崛起"),
    ("monster hunter wilds", "怪物猎人：荒野"),
    ("devil may cry 5", "鬼泣 5"),
    ("street fighter 6", "街头霸王 6"),
    ("tekken 8", "铁拳 8"),
    ("mortal kombat 1", "真人快打 1"),
    ("mortal kombat 11", "真人快打 11"),
    ("guilty gear strive", "罪恶装备：奋战"),
    ("dnf duel", "地下城与勇士：决斗"),
    ("the king of fighters xv", "拳皇 15"),
    ("samurai shodown", "侍魂：晓"),
    ("samurai shodown neogeo collection", "侍魂 NEOGEO 合集"),
    ("persona 5 royal", "女神异闻录 5 皇家版"),
    ("persona 3 reload", "女神异闻录 3 Reload"),
    ("metaphor refantazio", "暗喻幻想：ReFantazio"),
    ("yakuza like a dragon", "如龙 7：光与暗的去向"),
    ("like a dragon infinite wealth", "如龙 8"),
    ("castlevania anniversary collection", "恶魔城周年纪念合集"),
    ("silent hill 2", "寂静岭 2：重制版"),
    ("metal gear solid v the phantom pain", "合金装备 5：幻痛"),
    ("fortnite", "堡垒之夜"),
    ("rocket league", "火箭联盟"),
    ("fall guys", "糖豆人"),
    ("genshin impact", "原神"),
    ("honkai star rail", "崩坏：星穹铁道"),
    ("zenless zone zero", "绝区零"),
    ("wuthering waves", "鸣潮"),
    ("infinity nikki", "无限暖暖"),
    ("naraka bladepoint", "永劫无间"),
    ("valorant", "无畏契约"),
    ("league of legends", "英雄联盟"),
    ("destiny 2", "命运 2"),
    ("warframe", "星际战甲"),
    ("world of warships", "战舰世界"),
    ("world of tanks", "坦克世界"),
    ("war thunder", "战争雷霆"),
    ("path of exile", "流放之路"),
    ("path of exile 2", "流放之路 2"),
    ("dauntless", "无畏"),
    ("rogue company", "侠盗公司"),
    ("smite", "神之浩劫"),
    ("paladins", "枪火游侠"),
    ("magic the gathering arena", "万智牌：竞技场"),
    ("yu gi oh master duel", "游戏王：大师决斗"),
    ("albion online", "阿尔比恩 OL"),
    ("eve online", "星战前夜（EVE Online）"),
    ("dungeons & dragons idle champions", "龙与地下城：被遗忘国度的放置勇士"),
    ("idle champions of the forgotten realms", "被遗忘国度的放置勇士"),
    ("albion", "阿尔比恩 OL"),
    ("dark and darker", "越来越黑暗（Dark and Darker）"),
    ("the finals", "终极角逐（THE FINALS）"),
    ("once human", "七日世界"),
    ("delta force", "三角洲行动"),
    ("fragpunk", "界外狂潮"),
    // ===== Classic / Recent 2024-2026 Epic Freebies =====
    ("vampire the masquerade swansong", "吸血鬼：避世血族 绝唱"),
    ("bus simulator 21 next stop", "模拟巴士 21：下一站"),
    ("lego star wars", "乐高星球大战"),
    ("the spirit and the mouse", "小精灵与老鼠"),
    ("bear and breakfast", "熊与早餐"),
    ("empyrion galactic survival", "帝国：银河生存"),
    ("outliver tribulation", "劫后余生：磨难"),
    ("kardboard kings", "卡牌店模拟"),
    ("invincible presents atom eve", "无敌少侠：原子女侠伊芙"),
    ("castlevania", "恶魔城"),
    ("snakebird complete", "蛇鸟：完全版"),
    ("crying suns", "哀恸之日"),
    ("turmoil", "石油骚动"),
    ("cat quest", "猫咪斗恶龙"),
    ("cat quest ii", "猫咪斗恶龙 2"),
    ("cat quest iii", "猫咪斗恶龙 3"),
    ("the big con", "大骗局"),
    ("town of salem 2", "塞勒姆小镇 2"),
    ("industria", "工业区（INDUSTRIA）"),
    ("lisa the painful", "LISA：痛苦之旅"),
    ("lisa the joyful", "LISA：欢乐之旅"),
    ("lisa the definitive edition", "LISA：决定版"),
    ("circus electrique", "电气马戏团"),
    ("firestone", "火石：放置 RPG"),
    ("astro duel 2", "太空决斗 2"),
    ("deus ex mankind divided", "杀出重围：人类分裂"),
    ("the bridge", "桥"),
    ("lost castle", "失落城堡"),
    ("doors paradox", "门：悖论"),
    ("infinifactory", "无限工厂"),
    ("sail forth", "扬帆起航"),
    ("escape academy", "逃脱学院"),
    ("20 minutes till dawn", "黎明前 20 分钟"),
    ("a plague tale", "瘟疫传说"),
    ("melvor idle", "梅尔沃放置"),
    ("fallout 3 game of the year edition", "辐射 3：年度版"),
    ("human resource machine", "人力资源机器"),
    ("cursed to golf", "诅咒高尔夫"),
    ("dungeons 3", "地下城 3"),
    ("dungeons 4", "地下城 4"),
    ("eternal threads", "永恒之线"),
    ("blazing sails", "炽热之帆"),
    ("godlike burger", "神级汉堡"),
    ("soulstice", "灵魂之石"),
    ("model builder", "模型制作模拟器"),
    ("out of line", "出界"),
    ("the forest quartet", "森林四重奏"),
    ("spelldrifter", "法术漂流者"),
    ("911 operator", "911 接线员"),
    ("112 operator", "112 接线员"),
    ("homeworld", "家园"),
    ("black book", "黑书"),
    ("dodo peak", "渡渡鸟之峰"),
    ("severed steel", "断钢"),
    ("train valley 2", "火车山谷 2"),
    ("grime", "尘埃异变（GRIME）"),
    ("the dungeon of naheulbeuk", "纳赫鲁博王国地下城"),
    ("guacamelee", "墨西哥英雄大混战"),
    ("midnight ghost hunt", "午夜捉鬼"),
    ("against all odds", "逆境前行"),
    ("brawlhalla", "英灵乱战"),
    ("second extinction", "二次灭绝"),
    ("dying light enhanced edition", "消逝的光芒：增强版"),
    ("shapez", "异形工厂"),
    ("tunche", "通契"),
    ("the silent age", "沉默年代"),
    ("chess ultra", "终极象棋"),
    ("warhammer 40 000 gladius", "战锤 40K：格雷迪厄斯"),
    ("call of the sea", "海之呼唤"),
    ("rise of industry", "工业崛起"),
    ("duskers", "幽暗探索"),
    ("warpips", "战争像素"),
    ("recipe for disaster", "灾难配方"),
    ("city of gangsters", "黑帮之城"),
    ("adios", "再见（Adios）"),
    ("hell is others", "他人即地狱"),
    ("epistory typing chronicles", "纸境奇缘"),
    ("first class trouble", "头等舱危机"),
    ("shadow tactics", "影子战术：将军之刃"),
    ("eximius seize the frontline", "前线争锋"),
    ("encased", "穹顶之下"),
    ("them's fightin' herds", "群马乱斗"),
    ("costume quest 2", "万圣节大作战 2"),
    ("wildcat gun machine", "野猫枪机"),
    ("dark deity", "黑暗神祇"),
    ("alba a wildlife adventure", "阿尔芭：野生动物冒险"),
    ("filament", "灯丝"),
    ("rising storm 2 vietnam", "风起云涌 2：越南"),
    ("saturnalia", "农神节"),
    ("evoland legendary edition", "进化之地：传奇版"),
    ("toe jam & earl back in the groove", "外星双傻：重返节奏"),
    ("darkwood", "阴暗森林"),
    ("runbow", "彩虹奔跑"),
    ("the drone racing league simulator", "无人机竞速联盟模拟器"),
    ("slain back from hell", "弑杀：地狱归来"),
    ("ark", "方舟：生存进化"),
    ("spirit of the north", "北方之魂"),
    ("the captain", "船长"),
    ("hundred days winemaking simulator", "酿酒物语"),
    ("submerged hidden depths", "淹没：隐藏深处"),
    ("knockout city", "球胜大本营"),
    ("cook serve delicious 3", "烹调，上菜，美味 3"),
    ("unrailed", "一起开火车"),
    ("lawn mowing simulator", "割草模拟器"),
    ("tannenberg", "坦能堡"),
    ("wonder boy the dragon's trap", "神奇小子：龙之陷阱"),
    ("ancient enemy", "远古宿敌"),
    ("hood outlaws & legends", "绿林侠盗：亡命之徒与传奇"),
    ("geneforge 1 mutagen", "基因锻造 1：诱变剂"),
    ("iratus lord of the dead", "伊拉图斯：死之主"),
    ("a game of thrones the board game", "权力的游戏：桌游版"),
    ("supraland", "超大陆"),
    ("redout enhanced edition", "红视：增强版"),
    ("jotun valhalla edition", "巨人约顿：瓦尔哈拉版"),
    ("terraforming mars", "殖民火星"),
    ("just die already", "老头去死吧"),
    ("paradigm", "范式"),
    ("riverbond", "河畔之绊"),
    ("insurmountable", "孤山难越"),
    ("the vanishing of ethan carter", "伊森卡特的消失"),
    ("rogue legacy", "盗贼遗产"),
    ("rogue legacy 2", "盗贼遗产 2"),
    ("city of brass", "黄铜之城"),
    ("demon's tilt", "恶魔弹珠"),
    ("in sound mind", "心魔"),
    ("black widow recharged", "黑寡妇：重装上阵"),
    ("centipede recharged", "大蜈蚣：重装上阵"),
    ("cris tales", "水晶传说"),
    ("brothers a tale of two sons", "兄弟：双子传说"),
    ("windbound", "逆风停航"),
    ("daemon x machina", "机甲战魔"),
    ("relicta", "遗迹（Relicta）"),
    ("galactic civilizations iii", "银河文明 3"),
    ("gods will fall", "众神陨落（Gods Will Fall）"),
    ("godfall", "众神陨落（Godfall）"),
    ("mages of mystralia", "秘奥法师"),
    ("mutant year zero", "突变元年：伊甸园之路"),
    ("prison architect", "监狱建筑师"),
    ("godfall challenger edition", "众神陨落：挑战者版"),
    ("while true learn", "程序员升职记：机器学习"),
    ("the hunter call of the wild", "猎人：荒野的召唤"),
    ("guild of dungeoneering", "地下城工会"),
    ("kid a mnesia exhibition", "Kid A Mnesia 展览"),
    ("never alone", "永不孤单"),
    ("aven colony", "艾文殖民地"),
    ("darq complete edition", "DARQ：完整版"),
    ("among the sleep", "睡梦之中"),
    ("stubbs the zombie in rebel without a pulse", "僵尸斯塔布斯"),
    ("speed brawl", "极速乱斗"),
    ("tharsis", "塔尔西斯"),
    ("sheltered", "庇护所"),
    ("nioh the complete edition", "仁王：完全版"),
    ("yoku's island express", "尤库的小岛速递"),
    ("saints row the third remastered", "黑道圣徒 3：重制版"),
    ("automachef", "自动化大厨"),
    ("void bastards", "虚空混蛋"),
    ("rebel galaxy", "叛逆银河"),
    ("minit", "60 秒勇者（Minit）"),
    ("mothergunship", "母舰炮台"),
    ("train sim world 2", "模拟火车世界 2"),
    ("train sim world 3", "模拟火车世界 3"),
    ("train sim world 4", "模拟火车世界 4"),
    ("verdun", "凡尔登战役"),
    ("defense grid the awakening", "防御阵型：觉醒"),
    ("obscure", "晦暗"),
    ("obduction", "仰冲异界"),
    ("offworld trading company", "外星贸易公司"),
    ("bridge constructor the walking dead", "桥梁建筑师：行尸走肉"),
    ("ironcast", "铁甲铸造"),
    ("the spectrum retreat", "光谱撤退"),
    ("hell is other demons", "地狱恶魔"),
    ("the lion's song", "狮子之歌"),
    ("pine", "松树（Pine）"),
    ("idle champions", "被遗忘国度的放置勇士"),
    ("hand of fate 2", "命运之手 2"),
    ("deponia the complete journey", "德波尼亚：完整旅程"),
    ("ken follett's the pillars of the earth", "圣殿春秋"),
    ("the first tree", "第一棵树"),
    ("3 out of 10", "十分之三"),
    ("tales of the neon sea", "迷雾侦探"),
    ("creature in the well", "井中生物"),
    ("the fall", "坠落"),
    ("wargame red dragon", "战争游戏：红龙"),
    ("sunless sea", "无光之海"),
    ("sunless skies", "无光之空"),
    ("absolute drift", "绝对漂移"),
    ("halcyon 6", "翠鸟 6 号"),
    ("dandara trials of fear edition", "丹达拉：恐惧试炼版"),
    ("solitairica", "纸牌冒险"),
    ("night in the woods", "林中之夜"),
    ("defense grid", "防御阵型"),
    ("oddworld new 'n' tasty", "奇异世界：新鲜可口"),
    ("the world next door", "隔壁世界"),
    ("the textorcist", "打字驱魔师"),
    ("ghostbusters", "捉鬼敢死队"),
    ("pikuniku", "野餐大冒险"),
    ("rollercoaster tycoon 3", "过山车大亨 3"),
    ("stick it to the man", "粘土人"),
    ("railway empire", "铁路帝国"),
    ("where the water tastes like wine", "彼处水如酒"),
    ("shadowrun collection", "暗影狂奔合集"),
    ("god's trigger", "上帝的扳机"),
    ("the alto collection", "阿尔托合集"),
    ("wilmot's warehouse", "威尔莫特的仓库"),
    ("superbrothers sword & sworcery ep", "超级兄弟：剑与巫术"),
    ("barony", "男爵"),
    ("next up hero", "下一位英雄"),
    ("tacoma", "塔科马"),
    ("lifeless planet", "荒芜星球"),
    ("hue", "色彩（Hue）"),
    ("aer memories of old", "AER：古老的回忆"),
    ("stranger things 3 the game", "怪奇物语 3"),
    ("pathway", "路径（Pathway）"),
    ("death coming", "死神来了"),
    ("crashlands", "崩溃大陆"),
    ("wheels of aurelia", "奥蕾莉亚之轮"),
    ("close to the sun", "靠近太阳"),
    ("sherlock holmes crimes and punishments", "福尔摩斯：罪与罚"),
    ("gone home", "回家"),
    ("hob", "霍布（Hob）"),
    ("drawful 2", "你画我猜 2"),
    ("totally reliable delivery service", "可靠快递"),
    ("figment", "虚构世界"),
    ("figment 2 creed valley", "虚构世界 2：信念之谷"),
    ("tormentor x punisher", "折磨者 X 惩罚者"),
    ("the stanley parable", "史丹利的寓言"),
    ("the stanley parable ultra deluxe", "史丹利的寓言：终极豪华版"),
    ("anodyne 2 return to dust", "镇痛 2：归于尘土"),
    ("mutazione", "变异体"),
    ("gonner", "去死吧（GoNNER）"),
    ("inner space", "内部空间"),
    ("faeria", "仙境（Faeria）"),
    ("aztez", "阿兹特克"),
    ("carcassonne", "卡卡颂"),
    ("ticket to ride", "车票之旅"),
    ("horace", "霍勒斯"),
    ("sundered eldritch edition", "支离破碎：惊悚版"),
    ("darksiders warmastered edition", "暗黑血统：战神版"),
    ("darksiders ii deathinitive edition", "暗黑血统 2：终极版"),
    ("darksiders iii", "暗黑血统 3"),
    ("darksiders genesis", "暗黑血统：创世纪"),
    ("talos principle", "塔罗斯的法则"),
    ("faster than light", "超越光速"),
    ("ape out", "猿人逃出"),
    ("little inferno", "小小炼狱"),
    ("towerfall ascension", "塔倒：升天"),
    ("the wolf among us", "与狼同行"),
    ("the walking dead", "行尸走肉"),
    ("jotun", "巨人约顿"),
    ("bad north", "绝境北方"),
    ("the messenger", "信使"),
    ("ruiner", "毁灭者（RUINER）"),
    ("costume quest", "万圣节大作战"),
    ("everything", "万物"),
    ("batman arkham collection", "蝙蝠侠：阿卡姆合集"),
    ("conarium", "松果体"),
    ("the end is nigh", "终结将至"),
    ("last day of june", "六月衷曲"),
    ("stories untold", "未诉之事"),
    ("world of goo", "粘粘世界"),
    ("world of goo 2", "粘粘世界 2"),
    ("transistor", "晶体管"),
    ("slime rancher", "史莱姆牧场"),
    ("slime rancher 2", "史莱姆牧场 2"),
    ("thimbleweed park", "银莲公园"),
    ("the jackbox party pack", "杰克盒派对游戏包"),
    ("undying", "苏醒之路"),
    ("behind the frame the finest scenery", "倾听画语：最美好的景色"),
    ("beyond blue", "深海超越"),
    ("f1 manager 2024", "F1 车队经理 2024"),
    ("garden story", "花园故事"),
    ("botanicula", "植物精灵"),
    ("chuchu rocket", "啾啾火箭"),
    ("machinarium", "机械迷城"),
    ("samorost 3", "银河历险记 3"),
    ("happy game", "快乐游戏"),
    ("deliver at all costs", "使命必达"),
    ("gigapocalypse", "巨兽大破坏"),
    ("ogu and the secret forest", "奥古与秘密森林"),
    ("the operator", "接线员"),
    ("backpack hero", "背包英雄"),
    ("legion td 2", "军团战争 2"),
    ("pilgrims", "朝圣者"),
    ("keylocker", "键锁"),
    ("road redemption", "公路救赎"),
    ("hidden folks", "隐藏的人"),
    ("kittens game", "猫国建设者"),
    ("monument valley", "纪念碑谷"),
    ("monument valley 2", "纪念碑谷 2"),
    ("the battle of polytopia", "低模之战"),
    ("eastern exorcist", "斩妖行"),
    ("fear the spotlight", "聚光灯下的恐惧"),
    ("five nights at freddy's into the pit", "玩具熊的五夜后宫：深入深渊"),
    ("felix the reaper", "死神菲利克斯"),
    ("scourgebringer", "灾厄逆刃"),
    ("zero hour", "零时"),
    ("zoeti", "佐伊蒂"),
    ("godzilla voxel wars", "哥斯拉像素大战"),
    ("universe for sale", "宇宙待售"),
    ("the jackbox party pack 4", "杰克盒派对游戏包 4"),
    ("the darkside detective", "黑暗侦探"),
    ("jotunnslayer hordes of hel", "巨人杀手：暗黑之潮"),
    ("eternights", "永夜"),
    ("blood west", "血色西部"),
    ("sorry we're closed", "抱歉，我们打烊了"),
    ("paradise killer", "天堂岛杀手"),
    ("bloodstained ritual of the night", "血污：夜之仪式"),
    ("we were here together", "我们曾在一起"),
    ("cassette beasts", "磁带妖怪"),
    ("skald against the black priory", "吟游诗人：对抗黑修道院"),
    ("trine classic collection", "三位一体：经典合集"),
    ("trine 4 the nightmare prince", "三位一体 4：梦魇王子"),
    ("trine 5 a clockwork conspiracy", "三位一体 5：发条阴谋"),
    ("wildgate", "狂野之门"),
    ("styx master of shadows", "冥河：暗影大师"),
    ("styx shards of darkness", "冥河：黑暗碎片"),
    ("creaks", "嘎吱作响"),
    ("eastward", "风来之国"),
];

fn curated_zh_map() -> &'static HashMap<String, &'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::with_capacity(CURATED_ZH_TITLES.len());
        for &(en, zh) in CURATED_ZH_TITLES {
            m.entry(normalize_game_title_key(en)).or_insert(zh);
        }
        m
    })
}

/// Look up a curated mainstream Chinese title offline (returns `None` if unknown).
pub fn lookup_curated_epic_zh_title(raw_title: &str) -> Option<String> {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() {
        return None;
    }
    if contains_cjk(trimmed) {
        return Some(trimmed.to_string());
    }

    let norm = normalize_game_title_key(trimmed);
    let map = curated_zh_map();

    // 1. Exact normalized match
    if let Some(&zh) = map.get(&norm) {
        return Some(zh.to_string());
    }

    // 2. Edition suffix match: strip edition, look up base title, re-attach Chinese edition suffix
    let (base, ed_zh) = strip_edition_suffix(&norm);
    if base != norm {
        if let Some(&base_zh) = map.get(&base) {
            return Some(match ed_zh {
                Some(ed) if !base_zh.contains(ed) => format!("{}：{}", base_zh, ed),
                _ => base_zh.to_string(),
            });
        }
    }

    None
}

// ==================== Persistent Local Cache ====================

pub fn epic_zh_titles_cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("epic").join(EPIC_ZH_TITLES_CACHE_FILENAME)
}

pub fn load_zh_titles_cache(data_dir: &Path) -> EpicZhTitleCacheFile {
    let path = epic_zh_titles_cache_path(data_dir);
    if !path.is_file() || ensure_not_symlink(&path).is_err() {
        return EpicZhTitleCacheFile::default();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<EpicZhTitleCacheFile>(&s).ok())
        .unwrap_or_default()
}

static ZH_TITLES_CACHE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn zh_titles_cache_lock() -> &'static Mutex<()> {
    ZH_TITLES_CACHE_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn save_zh_titles_cache(data_dir: &Path, cache: &EpicZhTitleCacheFile) -> CoreResult<()> {
    let path = epic_zh_titles_cache_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(cache)?;
    let tmp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

/// Process-wide serialized read-modify-write for `zh-titles-cache.json`, preventing parallel
/// lost-update races across concurrent cover fetches and batch Steam artwork workers.
pub fn update_zh_titles_cache_atomic<F>(data_dir: &Path, mutator: F) -> CoreResult<()>
where
    F: FnOnce(&mut EpicZhTitleCacheFile),
{
    let _guard = zh_titles_cache_lock().lock();
    let mut cache = load_zh_titles_cache(data_dir);
    mutator(&mut cache);
    save_zh_titles_cache(data_dir, &cache)
}

/// Resolve a game's mainstream Chinese title instantaneously from offline sources
/// (Epic native CJK -> 420+ curated dictionary -> cached authoritative online lookup).
pub fn resolve_cached_or_curated_zh_title(
    raw_title: &str,
    cache: &EpicZhTitleCacheFile,
) -> Option<String> {
    if contains_cjk(raw_title) {
        return Some(raw_title.trim().to_string());
    }
    if let Some(zh) = lookup_curated_epic_zh_title(raw_title) {
        return Some(zh);
    }
    let key = normalize_game_title_key(raw_title);
    cache
        .entries
        .get(&key)
        .and_then(|e| e.zh_title.clone())
        .filter(|s| contains_cjk(s))
}

/// Look up cached Steam AppID (if discovered during authoritative title lookup) for fallback cover art.
pub fn lookup_cached_steam_appid(raw_title: &str, cache: &EpicZhTitleCacheFile) -> Option<u64> {
    let key = normalize_game_title_key(raw_title);
    cache.entries.get(&key).and_then(|e| e.steam_appid)
}

/// Return `true` if a cached negative lookup (`source == "none"` or `"offline"`) has exceeded
/// [`EPIC_ZH_NEGATIVE_CACHE_TTL_HOURS`] and should be retried online.
pub fn is_zh_cache_entry_stale(
    entry: &EpicZhTitleCacheEntry,
    now: chrono::DateTime<Utc>,
) -> bool {
    let has_cjk_title = entry.zh_title.as_deref().map(contains_cjk).unwrap_or(false);
    if has_cjk_title && !matches!(entry.source.as_str(), "none" | "offline") {
        return false;
    }
    if has_cjk_title {
        return false;
    }
    match chrono::DateTime::parse_from_rfc3339(&entry.checked_at) {
        Ok(ts) => (now - ts.with_timezone(&Utc)).num_hours() >= EPIC_ZH_NEGATIVE_CACHE_TTL_HOURS,
        Err(_) => true,
    }
}

// ==================== Legendary `locale = zh-CN` Config Helper ====================

/// Ensure `<legendary-config>/config.ini` has `[Legendary]\nlocale = zh-CN` without clobbering
/// any other sections or user preferences.
pub fn patch_legendary_config_ini_zh_cn(existing: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_legendary = false;
    let mut found_legendary = false;
    let mut wrote_locale = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_legendary && !wrote_locale {
                out.push("locale = zh-CN".to_string());
                wrote_locale = true;
            }
            in_legendary = trimmed.eq_ignore_ascii_case("[Legendary]");
            if in_legendary {
                found_legendary = true;
            }
            out.push(line.to_string());
            continue;
        }
        if in_legendary {
            if let Some((k, _)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("locale") {
                    if !wrote_locale {
                        out.push("locale = zh-CN".to_string());
                        wrote_locale = true;
                    }
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }

    if in_legendary && !wrote_locale {
        out.push("locale = zh-CN".to_string());
    } else if !found_legendary {
        if !out.is_empty() && !out.last().map(|s| s.is_empty()).unwrap_or(true) {
            out.push(String::new());
        }
        out.push("[Legendary]".to_string());
        out.push("locale = zh-CN".to_string());
    }

    let mut rendered = out.join("\n");
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }
    rendered
}

pub fn ensure_legendary_zh_locale_config(config_dir: &Path) -> CoreResult<()> {
    std::fs::create_dir_all(config_dir)?;
    let cfg_path = config_dir.join("config.ini");
    if cfg_path.exists() {
        ensure_not_symlink(&cfg_path)?;
    }
    let existing = std::fs::read_to_string(&cfg_path).unwrap_or_default();
    let updated = patch_legendary_config_ini_zh_cn(&existing);
    if updated != existing {
        std::fs::write(&cfg_path, updated)?;
    }
    Ok(())
}

// ==================== Authoritative Online Lookup (Steam CN + Wikidata) ====================

#[cfg(any(target_os = "linux", test))]
fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
        }
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn is_video_game_wikidata_description(desc: &str) -> bool {
    let lower = desc.to_ascii_lowercase();
    lower.contains("video game")
        || lower.contains("computer game")
        || lower.contains("action-adventure game")
        || lower.contains("role-playing game")
        || lower.contains("strategy game")
        || lower.contains("shooter game")
        || lower.contains("simulation game")
        || lower.contains("puzzle game")
        || lower.contains("platform game")
        || lower.contains("fighting game")
        || lower.contains("racing game")
        || lower.contains("survival game")
        || lower.contains("indie game")
        || lower.contains("roguelike")
        || lower.contains("metroidvania")
}

#[cfg(target_os = "linux")]
fn curl_get_json_simple(url: &str, timeout_secs: u64) -> Option<serde_json::Value> {
    let timeout_str = timeout_secs.to_string();
    let mut cmd = host_command("curl");
    cmd.args([
        "-sSL",
        "--fail",
        "--proto",
        "=https",
        "--max-redirs",
        "3",
        "--connect-timeout",
        "6",
        "--max-time",
        timeout_str.as_str(),
        "-A",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        url,
    ]);
    let out = run_command_with_timeout(cmd, Duration::from_secs(timeout_secs + 3)).ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

/// Extract trailing sequel number token (Arabic or Roman 2..=9) to avoid matching "Game" with "Game 2".
#[cfg(any(target_os = "linux", test))]
fn extract_sequel_number(title: &str) -> Option<u8> {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Check trailing ASCII digit directly attached (e.g., "死亡搁浅2" or "Civilization 6")
    if let Some(last_ch) = trimmed.chars().last() {
        if let Some(d) = last_ch.to_digit(10) {
            if (2..=9).contains(&d) {
                let before_last = &trimmed[..trimmed.len() - last_ch.len_utf8()];
                if !before_last
                    .chars()
                    .last()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
                {
                    return Some(d as u8);
                }
            }
        }
    }
    let norm = normalize_game_title_key(trimmed);
    let last_tok = norm.split_whitespace().last()?;
    match last_tok {
        "2" | "ii" => Some(2),
        "3" | "iii" => Some(3),
        "4" | "iv" => Some(4),
        "5" | "v" => Some(5),
        "6" | "vi" => Some(6),
        "7" | "vii" => Some(7),
        "8" | "viii" => Some(8),
        "9" | "ix" => Some(9),
        _ => None,
    }
}

/// Return `true` if a Steam search candidate looks like a non-game DLC/soundtrack/demo entry.
#[cfg(any(target_os = "linux", test))]
fn is_steam_non_game_candidate(name: &str) -> bool {
    let lower_name = name.to_ascii_lowercase();
    lower_name.contains("soundtrack")
        || lower_name.contains("artbook")
        || lower_name.contains("art book")
        || lower_name.contains("demo")
        || lower_name.contains("upgrade")
        || lower_name.contains("season pass")
        || lower_name.contains("原声")
        || lower_name.contains("试玩")
        || lower_name.contains("美术集")
}

/// Pure matcher over Steam Store `l=english` search items: ONLY returns an `appid` when an item's
/// normalized English title (or edition-stripped base title) strictly matches `target_title` AND
/// sequel numbers agree. Prevents Epic-exclusive games from falsely binding to unrelated Steam games.
#[cfg(any(target_os = "linux", test))]
fn match_steam_search_english_appid(
    items: &[serde_json::Value],
    target_title: &str,
) -> Option<u64> {
    let target_norm = normalize_game_title_key(target_title);
    let (target_base, _) = strip_edition_suffix(&target_norm);
    let target_seq = extract_sequel_number(target_title);

    for item in items.iter().take(10) {
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if is_steam_non_game_candidate(name) {
            continue;
        }
        let Some(appid) = item.get("id").and_then(|v| v.as_u64()) else {
            continue;
        };
        let item_norm = normalize_game_title_key(name);
        let (item_base, _) = strip_edition_suffix(&item_norm);
        let item_seq = extract_sequel_number(name);

        if item_seq != target_seq {
            continue;
        }
        if item_norm == target_norm || item_base == target_norm || item_base == target_base {
            return Some(appid);
        }
    }
    None
}

/// Extract the verified Simplified Chinese title for an already-verified `appid` from Steam Store
/// `l=schinese` search items (requiring genuine CJK text and sequel-number agreement).
#[cfg(any(target_os = "linux", test))]
fn extract_steam_cn_title_for_appid(
    items: &[serde_json::Value],
    verified_appid: u64,
    target_title: &str,
) -> Option<String> {
    let target_seq = extract_sequel_number(target_title);
    for item in items.iter().take(10) {
        let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
            continue;
        };
        if id != verified_appid {
            continue;
        }
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let trimmed = name.trim();
        if contains_cjk(trimmed) && extract_sequel_number(trimmed) == target_seq {
            return Some(trimmed.to_string());
        }
    }
    None
}

/// Look up a strictly verified Steam AppID online using Steam Store `l=english` search.
/// Useful for Steam CDN cover art fallback even when a game's Chinese title came from the curated dictionary.
pub fn lookup_steam_appid_online(raw_title: &str) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let norm = normalize_game_title_key(raw_title);
        let (base_norm, _) = strip_edition_suffix(&norm);
        let query_str = if base_norm.is_empty() {
            raw_title.trim().to_string()
        } else {
            base_norm
        };
        if query_str.is_empty() {
            return None;
        }
        let q = url_encode_query(&query_str);
        let en_url = format!(
            "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
            q
        );
        let en_val = curl_get_json_simple(&en_url, 8)?;
        let en_items = en_val.get("items")?.as_array()?;
        match_steam_search_english_appid(en_items, &query_str)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = raw_title;
        None
    }
}

/// Query Steam Store official English + CN search APIs for `(Option<zh_title>, Option<steam_appid>)`.
/// Strictly requires an exact normalized English title match before trusting a Steam AppID or CN title,
/// preventing Epic-exclusive titles from falsely binding to unrelated Steam games.
#[cfg(target_os = "linux")]
fn lookup_steam_cn_official(base_title: &str) -> (Option<String>, Option<u64>) {
    let q = url_encode_query(base_title);
    let en_url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
        q
    );
    let verified_appid = curl_get_json_simple(&en_url, 8)
        .and_then(|v| {
            v.get("items")
                .and_then(|arr| arr.as_array())
                .and_then(|items| match_steam_search_english_appid(items, base_title))
        });

    let Some(appid) = verified_appid else {
        return (None, None);
    };

    let cn_url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=schinese&cc=CN",
        q
    );
    let cn_from_search = curl_get_json_simple(&cn_url, 8).and_then(|v| {
        v.get("items")
            .and_then(|arr| arr.as_array())
            .and_then(|items| extract_steam_cn_title_for_appid(items, appid, base_title))
    });
    if cn_from_search.is_some() {
        return (cn_from_search, Some(appid));
    }

    // Fallback to exact `appdetails?appids=<id>&l=schinese&cc=CN` when CN search ranking differs
    let details_url = format!(
        "https://store.steampowered.com/api/appdetails?appids={}&l=schinese&cc=CN&filters=basic",
        appid
    );
    let cn_from_details = curl_get_json_simple(&details_url, 8).and_then(|v| {
        let appid_key = appid.to_string();
        let entry = v.get(appid_key.as_str())?;
        if !entry.get("success").and_then(|b| b.as_bool()).unwrap_or(false) {
            return None;
        }
        let name = entry.get("data")?.get("name")?.as_str()?.trim();
        if contains_cjk(name) && extract_sequel_number(name) == extract_sequel_number(base_title) {
            Some(name.to_string())
        } else {
            None
        }
    });

    (cn_from_details, Some(appid))
}

/// Query Wikidata official API for exact video-game entity `zh-cn` / `zh-hans` consensus title.
#[cfg(target_os = "linux")]
fn lookup_wikidata_zh_title(base_title: &str) -> Option<String> {
    let q = url_encode_query(base_title);
    let search_url = format!(
        "https://www.wikidata.org/w/api.php?action=wbsearchentities&search={}&language=en&format=json&limit=5",
        q
    );
    let search_val = curl_get_json_simple(&search_url, 8)?;
    let results = search_val.get("search")?.as_array()?;
    let target_norm = normalize_game_title_key(base_title);

    let mut matched_qid: Option<String> = None;
    for entry in results {
        let qid = entry.get("id").and_then(|v| v.as_str())?;
        let label = entry.get("label").and_then(|v| v.as_str()).unwrap_or("");
        let desc = entry.get("description").and_then(|v| v.as_str()).unwrap_or("");
        if !is_video_game_wikidata_description(desc) {
            continue;
        }
        if normalize_game_title_key(label) == target_norm {
            matched_qid = Some(qid.to_string());
            break;
        }
    }
    let qid = matched_qid?;

    let entity_url = format!(
        "https://www.wikidata.org/w/api.php?action=wbgetentities&ids={}&props=labels&languages=zh-cn|zh-hans|zh-sg|zh&format=json",
        qid
    );
    let ent_val = curl_get_json_simple(&entity_url, 8)?;
    let labels = ent_val.get("entities")?.get(&qid)?.get("labels")?;

    for lang in ["zh-cn", "zh-hans", "zh-sg", "zh"] {
        if let Some(val) = labels
            .get(lang)
            .and_then(|o| o.get("value"))
            .and_then(|v| v.as_str())
        {
            let trimmed = val.trim();
            if contains_cjk(trimmed) {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Resolve authoritative Chinese title online (Steam CN + Wikidata) and update local cache entry.
pub fn resolve_authoritative_zh_title_online(raw_title: &str) -> EpicZhTitleCacheEntry {
    if let Some(zh) = lookup_curated_epic_zh_title(raw_title) {
        return EpicZhTitleCacheEntry {
            zh_title: Some(zh),
            steam_appid: None,
            source: "curated".into(),
            checked_at: Utc::now().to_rfc3339(),
        };
    }

    #[cfg(target_os = "linux")]
    {
        let norm = normalize_game_title_key(raw_title);
        let (base_norm, ed_zh) = strip_edition_suffix(&norm);
        let query_str = if base_norm.is_empty() {
            raw_title.trim().to_string()
        } else {
            base_norm
        };

        let (steam_zh, steam_appid) = lookup_steam_cn_official(&query_str);
        // Prefer exact-entity Wikidata consensus title first (avoids Steam search ranking sequels #1),
        // then fall back to sequel-verified Steam Store CN official title!
        if let Some(mut wd_zh) = lookup_wikidata_zh_title(&query_str) {
            if let Some(ed) = ed_zh {
                if !wd_zh.contains(ed) {
                    wd_zh = format!("{}：{}", wd_zh, ed);
                }
            }
            return EpicZhTitleCacheEntry {
                zh_title: Some(wd_zh),
                steam_appid,
                source: "wikidata".into(),
                checked_at: Utc::now().to_rfc3339(),
            };
        }

        if let Some(mut zh) = steam_zh {
            if let Some(ed) = ed_zh {
                if !zh.contains(ed) {
                    zh = format!("{}：{}", zh, ed);
                }
            }
            return EpicZhTitleCacheEntry {
                zh_title: Some(zh),
                steam_appid,
                source: "steam_cn".into(),
                checked_at: Utc::now().to_rfc3339(),
            };
        }

        EpicZhTitleCacheEntry {
            zh_title: None,
            steam_appid,
            source: "none".into(),
            checked_at: Utc::now().to_rfc3339(),
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        EpicZhTitleCacheEntry {
            zh_title: None,
            steam_appid: None,
            source: "offline".into(),
            checked_at: Utc::now().to_rfc3339(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_dictionary_matches_mainstream_epic_titles_and_editions() {
        assert_eq!(
            lookup_curated_epic_zh_title("Control Ultimate Edition").as_deref(),
            Some("控制：终极合辑")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Death Stranding Director's Cut").as_deref(),
            Some("死亡搁浅：导演剪辑版")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Tomb Raider GAME OF THE YEAR EDITION").as_deref(),
            Some("古墓丽影 9：年度版")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Grand Theft Auto V: Premium Edition").as_deref(),
            Some("侠盗猎车手 V（GTA 5）：豪华版")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Sid Meier’s Civilization® VI").as_deref(),
            Some("文明 6")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("A Plague Tale: Innocence").as_deref(),
            Some("瘟疫传说：无罪")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Hogwarts Legacy").as_deref(),
            Some("霍格沃茨之遗")
        );
        // Preserves already-Chinese titles
        assert_eq!(
            lookup_curated_epic_zh_title("黑神话：悟空").as_deref(),
            Some("黑神话：悟空")
        );
        // Verified fixes for previously erroneous/blurb entries
        assert_eq!(
            lookup_curated_epic_zh_title("Windbound").as_deref(),
            Some("逆风停航")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Happy Game").as_deref(),
            Some("快乐游戏")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("DARQ: Complete Edition").as_deref(),
            Some("DARQ：完整版")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Creaks").as_deref(),
            Some("嘎吱作响")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Eastward").as_deref(),
            Some("风来之国")
        );
        // Non-CJK titles like INSIDE stay English rather than carrying blurbs
        assert_eq!(lookup_curated_epic_zh_title("INSIDE"), None);
        // Stacked edition suffixes peel cleanly
        assert_eq!(
            lookup_curated_epic_zh_title("Death Stranding Director's Cut Standard Edition")
                .as_deref(),
            Some("死亡搁浅：导演剪辑版")
        );
        assert_eq!(
            lookup_curated_epic_zh_title("Cyberpunk 2077 Digital Deluxe Edition").as_deref(),
            Some("赛博朋克 2077：数字豪华版")
        );
        // Never fabricates random translation for unknown titles
        assert_eq!(lookup_curated_epic_zh_title("Obscure Unknown Indie XYZ 999"), None);
    }

    #[test]
    fn curated_dictionary_has_zero_duplicates_and_all_cjk_values() {
        let mut seen = std::collections::HashSet::new();
        for &(en, zh) in CURATED_ZH_TITLES {
            let norm = normalize_game_title_key(en);
            assert!(
                seen.insert(norm.clone()),
                "Duplicate normalized key in CURATED_ZH_TITLES: '{}' (norm='{}')",
                en,
                norm
            );
            assert!(
                contains_cjk(zh) && zh == zh.trim(),
                "Curated entry '{}' must have trimmed CJK value, got '{}'",
                en,
                zh
            );
        }
    }

    #[test]
    fn steam_english_verification_rejects_epic_exclusive_mismatches() {
        let alan_wake_2_search = vec![
            serde_json::json!({ "id": 108710, "name": "Alan Wake" }),
            serde_json::json!({ "id": 202750, "name": "Alan Wake's American Nightmare" }),
        ];
        assert_eq!(
            match_steam_search_english_appid(&alan_wake_2_search, "Alan Wake 2"),
            None
        );

        let hades_search = vec![
            serde_json::json!({ "id": 1145361, "name": "Hades Original Soundtrack" }),
            serde_json::json!({ "id": 1145360, "name": "Hades" }),
        ];
        assert_eq!(
            match_steam_search_english_appid(&hades_search, "Hades"),
            Some(1145360)
        );

        let cn_items = vec![
            serde_json::json!({ "id": 1145360, "name": "黑帝斯" }),
            serde_json::json!({ "id": 1145350, "name": "黑帝斯 2" }),
        ];
        assert_eq!(
            extract_steam_cn_title_for_appid(&cn_items, 1145360, "Hades").as_deref(),
            Some("黑帝斯")
        );
    }

    #[test]
    fn negative_zh_cache_entries_expire_after_ttl() {
        let now = Utc::now();
        let fresh_none = EpicZhTitleCacheEntry {
            zh_title: None,
            steam_appid: None,
            source: "none".into(),
            checked_at: (now - chrono::Duration::hours(2)).to_rfc3339(),
        };
        assert!(!is_zh_cache_entry_stale(&fresh_none, now));

        let stale_none = EpicZhTitleCacheEntry {
            zh_title: None,
            steam_appid: None,
            source: "none".into(),
            checked_at: (now - chrono::Duration::hours(EPIC_ZH_NEGATIVE_CACHE_TTL_HOURS + 1))
                .to_rfc3339(),
        };
        assert!(is_zh_cache_entry_stale(&stale_none, now));

        let valid_resolved = EpicZhTitleCacheEntry {
            zh_title: Some("黑帝斯".into()),
            steam_appid: Some(1145360),
            source: "steam_cn".into(),
            checked_at: (now - chrono::Duration::days(30)).to_rfc3339(),
        };
        assert!(!is_zh_cache_entry_stale(&valid_resolved, now));
    }

    #[test]
    fn atomic_zh_cache_updates_preserve_all_parallel_writes() {
        let root = std::env::temp_dir().join(format!(
            "lindeck_zh_cache_race_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&root).unwrap();

        std::thread::scope(|scope| {
            for i in 0..8usize {
                let dir_ref = &root;
                scope.spawn(move || {
                    update_zh_titles_cache_atomic(dir_ref, |cache| {
                        cache.entries.insert(
                            format!("parallel game {}", i),
                            EpicZhTitleCacheEntry {
                                zh_title: Some(format!("并行游戏 {}", i)),
                                steam_appid: Some(1000 + i as u64),
                                source: "steam_cn".into(),
                                checked_at: Utc::now().to_rfc3339(),
                            },
                        );
                    })
                    .unwrap();
                });
            }
        });

        let final_cache = load_zh_titles_cache(&root);
        assert_eq!(final_cache.entries.len(), 8);
        for i in 0..8usize {
            let entry = final_cache
                .entries
                .get(&format!("parallel game {}", i))
                .expect("parallel entry must not be lost");
            assert_eq!(entry.steam_appid, Some(1000 + i as u64));
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn legendary_config_ini_patch_sets_zh_cn_and_preserves_other_sections() {
        let orig = "[default]\ninstall_dir = /home/deck/Games/Epic\n\n[Legendary]\ndisable_update_check = true\n";
        let patched = patch_legendary_config_ini_zh_cn(orig);
        assert!(patched.contains("install_dir = /home/deck/Games/Epic"));
        assert!(patched.contains("disable_update_check = true"));
        assert!(patched.contains("locale = zh-CN"));

        let patched_again = patch_legendary_config_ini_zh_cn(&patched);
        assert_eq!(patched, patched_again);

        let from_empty = patch_legendary_config_ini_zh_cn("");
        assert_eq!(from_empty, "[Legendary]\nlocale = zh-CN\n");
    }

    #[test]
    fn url_encoding_and_wikidata_game_filter_work() {
        assert_eq!(url_encode_query("A Plague Tale"), "A+Plague+Tale");
        assert!(is_video_game_wikidata_description("2019 open world action video game"));
        assert!(!is_video_game_wikidata_description("2019 soundtrack album by Ludvig"));
        assert_eq!(extract_sequel_number("死亡搁浅2"), Some(2));
        assert_eq!(extract_sequel_number("Death Stranding"), None);
        assert_eq!(extract_sequel_number("Civilization VI"), Some(6));
        assert_ne!(
            extract_sequel_number("Death Stranding"),
            extract_sequel_number("死亡搁浅2")
        );
    }
}
