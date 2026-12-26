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
    const/16 v0, 0x141
    :again
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    add-int/lit8 v0, v0, 0x1
    if-lt v0, p0, :again
    return-void
.end method
