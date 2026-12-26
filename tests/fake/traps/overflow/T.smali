.class public LT;
.super Ljava/lang/Object;

.method public static show(I)Ljava/lang/String;
    .locals 3
    add-int/lit8 v0, p0, 0x1
    invoke-static {v0}, Ljava/lang/Integer;->toString(I)Ljava/lang/String;
    move-result-object v0
    return-object v0
.end method

.method public static test(I)V
    .locals 4
    const v0, 0x7fffffff
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
