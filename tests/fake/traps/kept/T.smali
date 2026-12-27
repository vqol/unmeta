.class public LT;
.super Ljava/lang/Object;
.field static mine:[I
.method public static keep([I)Ljava/lang/String;
    .locals 2
    sput-object p0, LT;->mine:[I
    const/4 v1, 0x0
    aget v0, p0, v1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
.method public static change()V
    .locals 2
    const/4 v1, 0x0
    sget-object v0, LT;->mine:[I
    aput v1, v0, v1
    return-void
.end method
.method public static test()V
    .locals 3
    const/4 v1, 0x1
    new-array v0, v1, [I
    const/4 v1, 0x0
    const/4 v2, 0x5
    aput v2, v0, v1
    invoke-static {v0}, LT;->keep([I)Ljava/lang/String;
    invoke-static {}, LT;->change()V
    invoke-static {v0}, LT;->keep([I)Ljava/lang/String;
    return-void
.end method
