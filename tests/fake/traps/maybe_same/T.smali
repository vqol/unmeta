.class public LT;
.super Ljava/lang/Object;
.method public static show([I)Ljava/lang/String;
    .locals 2
    const/4 v1, 0x0
    aget v0, p0, v1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method
.method public static test(I)V
    .locals 5
    const/4 v1, 0x1
    new-array v0, v1, [I
    new-array v2, v1, [I
    move-object v3, v2
    if-eqz p0, :on
    move-object v3, v0
    :on
    const/4 v4, 0x0
    aput v1, v3, v4
    invoke-static {v0}, LT;->show([I)Ljava/lang/String;
    return-void
.end method
