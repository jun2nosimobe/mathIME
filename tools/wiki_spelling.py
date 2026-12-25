"""Wikipedia の語の書き方をそろえる (tools/phrases.py と tools/word_counts.py)。書き方が割れている語は右にする
(陰函数定理 と 陰関数定理 が並んで予測の枠を 2 つ使ったり、函数 の後の組が 関数 に効かなかったりしないように)。"""
SAME = {"函数": "関数", "函手": "関手", "線形": "線型", "共軛": "共役", "準同形": "準同型", "ベキ": "冪", "べき": "冪", "交差": "交叉"}


def spelled(text):
    for a, b in SAME.items():
        text = text.replace(a, b)
    return text
