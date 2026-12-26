.class public LT;
.super Ljava/lang/Object;

.method public static show(JI)Ljava/lang/String;
    .locals 3
    long-to-int v0, p0
    add-int/2addr v0, p2
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const-wide v0, 0x100000141L
    const/4 v2, 0x5
    invoke-static {v0, v1, v2}, LT;->show(JI)Ljava/lang/String;
    return-void
.end method
