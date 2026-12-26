.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    const/4 v1, 0x3
    new-array v0, v1, [C
    const/4 v1, 0x0
    const/16 v2, 0x61
    aput-char v2, v0, v1
    const/4 v1, 0x1
    const v2, 0xd800
    aput-char v2, v0, v1
    const/4 v1, 0x2
    const/16 v2, 0x62
    aput-char v2, v0, v1
    invoke-static {v0}, Ljava/lang/String;->valueOf([C)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const/4 v0, 0x5
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
