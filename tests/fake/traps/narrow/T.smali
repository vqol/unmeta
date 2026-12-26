.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    int-to-byte v0, p0
    int-to-char v1, p0
    add-int/2addr v0, v1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const/4 v0, -0x1
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
