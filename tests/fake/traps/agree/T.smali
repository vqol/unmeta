.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    invoke-static {p0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    if-eqz p0, :right
    const/16 v0, 0x141
    goto :join
    :right
    const/16 v0, 0x141
    :join
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
