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
    :begin
    div-int v1, v0, p0
    const/16 v0, 0x242
    add-int/lit8 v2, p0, -0x1
    div-int v1, v0, v2
    :end
    .catch Ljava/lang/ArithmeticException; {:begin .. :end} :caught
    return-void
    :caught
    move-exception v3
    invoke-static {v0}, LT;->show(I)Ljava/lang/String;
    return-void
.end method
