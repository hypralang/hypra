//! Character references: `&eacute;`, `&#233;`, `&#xe9;`.

/// Named characters, each followed by its code point: all of HTML 4's, and the common ones since.
const NAMED: &str = "\
    AElig c6 Aacute c1 Acirc c2 Agrave c0 Alpha 391 Aring c5 Atilde c3 Auml c4 Beta 392 Ccedil c7 Chi 3a7 Dagger \
    2021 Delta 394 ETH d0 Eacute c9 Ecirc ca Egrave c8 Epsilon 395 Eta 397 Euml cb Gamma 393 Iacute cd Icirc ce \
    Igrave cc Iota 399 Iuml cf Kappa 39a Lambda 39b Mu 39c NewLine a Ntilde d1 Nu 39d OElig 152 Oacute d3 Ocirc d4 \
    Ograve d2 Omega 3a9 Omicron 39f Oslash d8 Otilde d5 Ouml d6 Phi 3a6 Pi 3a0 Prime 2033 Psi 3a8 Rho 3a1 Scaron 160 \
    Sigma 3a3 THORN de Tab 9 Tau 3a4 Theta 398 Uacute da Ucirc db Ugrave d9 Upsilon 3a5 Uuml dc Xi 39e Yacute dd \
    Yuml 178 ZeroWidthSpace 200b Zeta 396 aacute e1 acirc e2 acute b4 aelig e6 agrave e0 alefsym 2135 alpha 3b1 amp \
    26 and 2227 ang 2220 apos 27 aring e5 ast 2a asymp 2248 atilde e3 auml e4 bdquo 201e beta 3b2 bigstar 2605 blk14 \
    2591 block 2588 breve 2d8 brvbar a6 bsol 5c bull 2022 cap 2229 caron 2c7 ccedil e7 cedil b8 cent a2 check 2713 \
    checkmark 2713 chi 3c7 circ 2c6 clubs 2663 colon 3a comma 2c commat 40 cong 2245 copy a9 copysr 2117 crarr 21b5 \
    cross 2717 cup 222a curren a4 dArr 21d3 dagger 2020 darr 2193 dash 2010 deg b0 delta 3b4 diams 2666 divide f7 \
    dollar 24 dot 2d9 dtri 25bf eacute e9 ecirc ea egrave e8 empty 2205 emsp 2003 ensp 2002 epsilon 3b5 equals 3d \
    equiv 2261 eta 3b7 eth f0 euml eb euro 20ac excl 21 exist 2203 female 2640 fnof 192 forall 2200 frac12 bd frac13 \
    2153 frac14 bc frac15 2155 frac18 215b frac23 2154 frac34 be frac38 215c frac58 215d frac78 215e frasl 2044 \
    gamma 3b3 ge 2265 grave 60 gt 3e hArr 21d4 hairsp 200a half bd harr 2194 hearts 2665 hellip 2026 horbar 2015 \
    hyphen 2010 iacute ed icirc ee iexcl a1 igrave ec image 2111 infin 221e inodot 131 int 222b iota 3b9 iquest bf \
    isin 2208 iuml ef kappa 3ba lArr 21d0 lambda 3bb lang 2329 laquo ab larr 2190 lbrace 7b lbrack 5b lceil 2308 \
    lcub 7b ldquo 201c le 2264 lfloor 230a lowast 2217 lowbar 5f loz 25ca lpar 28 lrm 200e lsaquo 2039 lsqb 5b lsquo \
    2018 lt 3c ltri 25c3 macr af male 2642 mdash 2014 micro b5 middot b7 minus 2212 mu 3bc nabla 2207 nbsp a0 ndash \
    2013 ne 2260 ni 220b not ac notin 2209 nsub 2284 ntilde f1 nu 3bd num 23 numero 2116 numsp 2007 oacute f3 ocirc \
    f4 oelig 153 ograve f2 oline 203e omega 3c9 omicron 3bf oplus 2295 or 2228 ordf aa ordm ba oslash f8 otilde f5 \
    otimes 2297 ouml f6 para b6 part 2202 percnt 25 period 2e permil 2030 perp 22a5 phi 3c6 phone 260e pi 3c0 piv \
    3d6 plus 2b plusmn b1 pound a3 prime 2032 prod 220f prop 221d psi 3c8 puncsp 2008 quest 3f quot 22 rArr 21d2 \
    radic 221a rang 232a raquo bb rarr 2192 rbrace 7d rbrack 5d rceil 2309 rcub 7d rdquo 201d real 211c reg ae \
    rfloor 230b rho 3c1 ring 2da rlm 200f rpar 29 rsaquo 203a rsqb 5d rsquo 2019 rtri 25b9 sbquo 201a scaron 161 \
    sdot 22c5 sect a7 semi 3b shy ad sigma 3c3 sigmaf 3c2 sim 223c sol 2f spades 2660 squ 25a1 star 2606 starf 2605 \
    sub 2282 sube 2286 sum 2211 sup 2283 sup1 b9 sup2 b2 sup3 b3 supe 2287 szlig df tau 3c4 there4 2234 theta 3b8 \
    thetasym 3d1 thinsp 2009 thorn fe tilde 2dc times d7 trade 2122 uArr 21d1 uacute fa uarr 2191 ucirc fb ugrave f9 \
    uml a8 upsih 3d2 upsilon 3c5 utri 25b5 uuml fc verbar 7c vert 7c weierp 2118 xi 3be yacute fd yen a5 yuml ff \
    zeta 3b6 zwj 200d zwnj 200c \
";

/// Text with its character references replaced. In an attribute, `&copy=1` is part of a URL and stays.
pub fn decoded(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        match reference(rest, attribute) {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

/// The character the text after a `&` names, and the length of the name.
fn reference(text: &str, attribute: bool) -> Option<(char, usize)> {
    let semicolon = |len: usize| len + usize::from(text[len..].starts_with(';'));
    if let Some(number) = text.strip_prefix('#') {
        let hex = number.starts_with(['x', 'X']);
        let digits = if hex { &number[1..] } else { number };
        let radix = if hex { 16 } else { 10 };
        let len = digits.find(|c: char| !c.is_digit(radix)).unwrap_or(digits.len());
        let code = u32::from_str_radix(digits.get(..len).filter(|d| !d.is_empty())?, radix).unwrap_or(0xfffd);
        return Some((character(code), semicolon(1 + usize::from(hex) + len)));
    }
    let len = text.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(text.len());
    let named = |name: &str| {
        let mut words = NAMED.split_ascii_whitespace();
        while let (Some(word), Some(code)) = (words.next(), words.next()) {
            if word == name {
                return u32::from_str_radix(code, 16).ok().and_then(char::from_u32);
            }
        }
        None
    };
    let c = named(&text[..len])?;
    if text[len..].starts_with(';') {
        return Some((c, len + 1));
    }
    // the oldest names work without their semicolon
    let old = c <= '\u{ff}' && !matches!(&text[..len], "apos" | "num") || matches!(c, '<' | '>');
    (old && !(attribute && text[len..].starts_with('='))).then_some((c, len))
}

/// What a numbered reference means: 128 to 159 are Windows' characters, as browsers read them.
fn character(code: u32) -> char {
    const WINDOWS: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match code {
        0x80..=0x9f => WINDOWS.chars().nth(code as usize - 0x80).unwrap_or('\u{fffd}'),
        0 => '\u{fffd}',
        _ => char::from_u32(code).unwrap_or('\u{fffd}'),
    }
}
