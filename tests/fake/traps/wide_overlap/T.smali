.class public LT;
.super Ljava/lang/Object;

.method public static show(J)Ljava/lang/String;
    .locals 3
    const/16 v0, 0x20
    shr-long v1, p0, v0
    long-to-int v0, v1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const-wide v1, 0x14100000000L
    int-to-long v0, p0
    move-wide v1, v0
    invoke-static {v1, v2}, LT;->show(J)Ljava/lang/String;
    return-void
.end method
